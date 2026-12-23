//! Something that waits for a person: who it is from, what it is, and all it
//! takes to deal with it. It stands as a card, or, where somebody asks them
//! something, as those words straight on the canvas.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, AnyElement, App, Div, IntoElement, ParentElement, PathBuilder, RenderOnce,
    SharedString, Styled, Window,
};

use super::{figure, lifted, site_mark, words, Hears, Prose, Run, Scale, Trace};
use crate::parts::found::Whose;
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Look, People, Step};

/// Something that has passed, or has not.
#[derive(Clone, Default)]
pub struct Passed {
    pub name: SharedString,
    pub passed: bool,
    pub note: SharedString,
}

#[derive(IntoElement)]
pub struct Waiting {
    pub id: SharedString,
    pub name: SharedString,
    /// Who it is from, or where it is, if that is not said for all of them.
    pub who: SharedString,
    pub whose: Option<Whose>,
    pub when: SharedString,
    pub why: Vec<Run>,
    /// Their own words.
    pub says: SharedString,
    /// What the person could answer.
    pub reply: SharedString,
    pub steps: Vec<Passed>,
    /// What a change adds, and what it takes away.
    pub change: Option<(u32, u32)>,
    pub press: Option<AnyElement>,
    /// Somebody asks, and their words are what one reads first.
    pub asked: bool,
    pub over: bool,
    pub trace: Trace,
    pub open: Hears<SharedString>,
    pub scale: Scale,
}

const IN: f32 = 16.;
const FACE: f32 = 24.;
const MARK: f32 = 16.;
const BAR: f32 = 4.;

/// 1046 as one reads it.
fn grouped(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The first letter of who it is from, as the people of the window have it.
fn face(name: &str, side: f32, look: &Look, s: Scale) -> Div {
    let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(s.at(side))
        .rounded(s.at(side) / 2.)
        .bg(look.fill.quiet_on)
        .child(words(letter, text::caption(), 1, look.ink.primary, s))
}

impl Waiting {
    fn head(&self, look: &Look, s: Scale) -> Option<Div> {
        let from = match (&self.whose, self.who.is_empty()) {
            (_, false) => Some((face(&self.who, FACE, look, s), self.who.clone())),
            (Some(whose), true) => Some((
                site_mark(whose.icon.clone(), &whose.name, MARK, look, s),
                whose.name.clone(),
            )),
            (None, true) => None,
        };
        if from.is_none() && self.when.is_empty() {
            return None;
        }
        let when = (!self.when.is_empty()).then(|| {
            let when = words(self.when.clone(), text::small(), 1, look.ink.tertiary, s).figures();
            when.flex_none()
                .when(from.is_some(), |el| el.max_w(gpui::relative(0.6)))
        });
        let head = div()
            .flex()
            .items_center()
            .h(s.at(FACE))
            .gap(s.of(space::s8()));
        Some(match from {
            Some((mark, name)) => head
                .child(mark)
                .child(
                    words(name, text::label(), 1, look.ink.secondary, s)
                        .when(!self.asked, gpui::Styled::flex_1),
                )
                .children(when),
            None => head.children(when),
        })
    }

    fn told(&mut self, step: Step, look: &Look, s: Scale) -> Option<Prose> {
        (!self.why.is_empty()).then(|| Prose {
            id: format!("{}-why", self.id).into(),
            runs: std::mem::take(&mut self.why),
            step,
            ink: look.ink.secondary,
            lines: Some(6),
            trace: self.trace.clone(),
            open: self.open.clone(),
            scale: s,
        })
    }

    /// What takes one press. Words they could send stand beside it, whole, so
    /// that nothing goes unseen.
    fn act(&mut self, look: &Look, s: Scale) -> Option<Div> {
        if self.reply.is_empty() {
            return self.press.take().map(|press| div().flex().child(press));
        }
        let reply = self.reply.clone();
        let says = (self.trace).words(reply, text::body(), 8, look.ink.primary, s);
        Some(
            div()
                .flex()
                .items_end()
                .gap(s.of(space::s12()))
                .rounded(s.of(radius::card()))
                .bg(look.fill.quiet)
                .pl(s.of(space::s12()))
                .p(s.of(space::s6()))
                .child(says.flex_1().py(s.of(space::s6())).pl(s.of(space::s6())))
                .children(self.press.take()),
        )
    }
}

fn steps(steps: Vec<Passed>, look: &Look, s: Scale) -> Div {
    let row = |step: Passed| {
        let (sign, ink, ground) = match step.passed {
            true => (Sign::Tick, look.ink.secondary, look.fill.quiet_on),
            false => (Sign::Close, People::on(), look.status.bad.solid),
        };
        let (name, name_ink) = match step.passed {
            true => (text::body(), look.ink.secondary),
            false => (text::label(), look.ink.primary),
        };
        div()
            .flex()
            .items_start()
            .gap(s.of(space::s8()))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(s.of(name.line))
                    .rounded_full()
                    .bg(ground)
                    .child(
                        Glyph::new(sign)
                            .size(s.of(size::icon_s()) * 0.75)
                            .color(ink),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .gap_x(s.of(space::s8()))
                    .child(words(step.name, name, 2, name_ink, s))
                    .when(!step.note.is_empty(), |el| {
                        el.child(words(step.note, text::body(), 3, look.ink.tertiary, s))
                    }),
            )
    };
    div()
        .flex()
        .flex_col()
        .gap(s.of(space::s8()))
        .children(steps.into_iter().map(row))
}

/// How much comes and how much goes.
fn change((more, less): (u32, u32), look: &Look, s: Scale) -> Div {
    let all = (more + less).max(1) as f32;
    let part = |n: u32, ink| {
        div()
            .h(s.at(BAR))
            .rounded_full()
            .bg(ink)
            .min_w(s.at(BAR))
            .w(gpui::relative(n as f32 / all))
    };
    let said = |words: String| look_figures(words, look, s);
    div()
        .flex()
        .flex_col()
        .gap(s.of(space::s6()))
        .child(
            div()
                .flex()
                .gap(s.at(2.))
                .when(more > 0, |el| el.child(part(more, look.status.good.solid)))
                .when(less > 0, |el| el.child(part(less, look.status.bad.solid))),
        )
        .child(
            div()
                .flex()
                .gap(s.of(space::s12()))
                .child(said(format!("+{}", grouped(more))))
                .child(said(format!("−{}", grouped(less)))),
        )
}

fn look_figures(said: String, look: &Look, s: Scale) -> Div {
    words(said, text::small(), 1, look.ink.tertiary, s).figures()
}

impl RenderOnce for Waiting {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let head = self.head(&look, s);
        if self.asked {
            let says = format!("“{}”", self.says);
            let why = self.told(text::reading(), &look, s);
            let act = self.act(&look, s);
            return div()
                .size_full()
                .flex()
                .flex_col()
                .gap(s.of(space::s12()))
                .py(s.of(space::s12()))
                .children(head)
                .child(self.trace.words(says, figure(), 8, look.ink.primary, s))
                .children(why)
                .children(act.map(|act| act.mt(s.of(space::s4()))));
        }
        let corner = s.of(radius::card());
        let ground = match self.over {
            true => look.tone.overlay,
            false => look.tone.raised,
        };
        let why = self.told(text::body(), &look, s);
        let act = self.act(&look, s);
        let says = (!self.says.is_empty()).then(|| {
            let says = format!("“{}”", self.says);
            (self.trace).words(says, text::body(), 4, look.ink.secondary, s)
        });
        let low = self.change.is_some() || act.is_some();
        lifted(corner, &look)
            .rounded(corner)
            .bg(ground)
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .p(s.at(IN))
            .children(head)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s6()))
                    .child((self.trace).words(self.name, text::title(), 3, look.ink.primary, s))
                    .children(why)
                    .children(says),
            )
            .when(!self.steps.is_empty(), |el| {
                el.child(steps(self.steps, &look, s))
            })
            .when(low, |el| {
                el.child(div().flex_1()).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(s.of(space::s12()))
                        .children(self.change.map(|c| change(c, &look, s)))
                        .children(act),
                )
            })
    }
}

/// Where all of them are.
#[derive(IntoElement)]
pub struct There {
    pub whose: Whose,
    pub scale: Scale,
}

impl RenderOnce for There {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (look, s) = (cx.look(), self.scale);
        let Whose { name, icon } = self.whose;
        div()
            .flex()
            .items_center()
            .gap(s.of(space::s8()))
            .child(site_mark(icon, &name, MARK, &look, s))
            .child(words(name, text::label(), 1, look.ink.secondary, s))
    }
}

/// From one thing to the one that waits for it.
#[derive(IntoElement)]
pub struct Then {
    /// It points down, in a column.
    pub down: bool,
    pub scale: Scale,
}

impl Then {
    pub const LONG: f32 = 40.;
    const HEAD: f32 = 5.;
}

impl RenderOnce for Then {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ink = cx.look().ink.tertiary;
        let (s, down) = (self.scale, self.down);
        let arrow = canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                let at = |along: f32, off: f32| {
                    let centre = b.center();
                    let from = if down { b.origin.y } else { b.origin.x };
                    let long = if down { b.size.height } else { b.size.width };
                    let end = from + long * along;
                    match down {
                        true => point(centre.x + s.at(off), end - s.at(off.abs())),
                        false => point(end - s.at(off.abs()), centre.y + s.at(off)),
                    }
                };
                let mut path = PathBuilder::stroke(s.of(line::edge()) * 1.5);
                path.move_to(at(0.12, 0.));
                path.line_to(at(0.88, 0.));
                path.move_to(at(0.88, -Self::HEAD));
                path.line_to(at(0.88, 0.));
                path.line_to(at(0.88, Self::HEAD));
                if let Ok(path) = path.build() {
                    window.paint_path(path, ink);
                }
            },
        );
        let long = s.at(Self::LONG);
        match down {
            true => arrow.w_full().h(long * 0.8),
            false => arrow.w(long).h_full(),
        }
    }
}
