//! Two sides against each other: how it stands between them, or when they
//! meet. Large where it is what is looked for, and as a row among others.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, App, Div, Hsla, IntoElement, ObjectFit, ParentElement, RenderImage, RenderOnce,
    SharedString, Styled, StyledImage as _, Window,
};

use super::sheet::{ground, width, PAD};
use super::{fit, fit_line, high, lifted, say, site_mark, Scale, Shelf};
use crate::material::focus_ring;
use crate::parts::Typed as _;
use crate::tokens::{radius, text, ActiveLook, Look, Step};

/// One of the two.
#[derive(Clone, Default)]
pub struct Party {
    pub name: SharedString,
    pub badge: Option<Arc<RenderImage>>,
    /// What it has so far.
    pub score: Option<SharedString>,
    /// The other one has more.
    pub lost: bool,
}

/// Both, as large as an answer.
#[derive(Clone, IntoElement)]
pub struct Versus {
    pub sides: [Party; 2],
    /// Between them while neither has anything: when they meet.
    pub at: SharedString,
    /// Under that, the most needed first: how far it is, the day, what for.
    pub told: Vec<SharedString>,
    /// How wide it stands there.
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

fn badge(party: &Party, side: f32, look: &Look, scale: Scale) -> Div {
    match &party.badge {
        Some(badge) => div().flex_none().size(scale.at(side)).child(
            img(badge.clone())
                .size_full()
                .object_fit(ObjectFit::Contain),
        ),
        None => site_mark(None, &party.name, side, look, scale),
    }
}

impl Party {
    fn ink(&self, look: &Look) -> Hsla {
        match self.lost {
            true => look.ink.tertiary,
            false => look.ink.primary,
        }
    }
}

impl Versus {
    const BADGE: f32 = 60.;
    const IN: f32 = 20.;
    const AIR: f32 = 10.;
    /// What stands between them takes this much of the width.
    const BETWEEN: f32 = 0.38;

    pub fn height() -> f32 {
        2. * Self::IN + Self::BADGE + Self::AIR + high(text::title(), 1)
    }
}

impl RenderOnce for Versus {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let between = (self.wide - 2. * Self::IN) * Self::BETWEEN;
        let side = (self.wide - 2. * Self::IN - between) / 2.;
        let party = |party: &Party| {
            let name = fit(&party.name, text::title(), side, 1, cx);
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(s.at(Self::AIR))
                .child(badge(party, Self::BADGE, &look, s))
                .child(say(name, text::title(), 1, look.ink.primary, s))
        };
        let [one, other] = &self.sides;
        let big = |words: SharedString, ink| say(words, text::display(), 1, ink, s).figures();
        let middle = match (&one.score, &other.score) {
            (Some(a), Some(b)) => div()
                .flex()
                .items_center()
                .gap(s.at(14.))
                .child(big(a.clone(), one.ink(&look)))
                .child(big("–".into(), look.ink.tertiary))
                .child(big(b.clone(), other.ink(&look))),
            _ => div().child(big(self.at.clone(), look.ink.primary)),
        };
        let mut told = self.told.into_iter();
        let state = told.next().unwrap_or_default();
        let rest: Vec<SharedString> = told.collect();
        let rest: Vec<&str> = rest.iter().map(AsRef::as_ref).collect();
        let rest = fit_line(&rest, text::small(), between, cx);
        let near = self.shelf.over || self.shelf.open;
        let face = match near {
            true => look.tone.overlay,
            false => look.tone.raised,
        };
        lifted(corner, &look)
            .relative()
            .rounded(corner)
            .bg(face)
            .px(s.at(Self::IN))
            .flex()
            .items_center()
            .child(party(one))
            .child(
                div()
                    .flex_none()
                    .w(s.at(between))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(middle)
                    .child(say(state, text::label(), 1, look.ink.secondary, s))
                    .child(say(rest, text::small(), 1, look.ink.tertiary, s).mt(s.at(2.))),
            )
            .child(party(other))
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}

/// The same as a row: a line for each, and when it was at the end.
#[derive(Clone, IntoElement)]
pub struct VersusRow {
    pub sides: [Party; 2],
    pub day: SharedString,
    /// How far it is, or when it begins.
    pub state: SharedString,
    /// How wide it stands there.
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl VersusRow {
    const ROOM: f32 = 8.;
    const BADGE: f32 = 16.;
    const LINE: f32 = 22.;
    pub const HEIGHT: f32 = 2. * (Self::ROOM + Self::LINE);

    /// How wide what stands at its end is.
    fn end(&self, cx: &App) -> f32 {
        let day = width(&self.day, text::small(), cx);
        day.max(width(&self.state, text::small(), cx))
    }
}

impl RenderOnce for VersusRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let end = self.end(cx);
        let step: Step = text::label();
        let scores = self.sides.iter().filter_map(|side| side.score.as_ref());
        let score = scores
            .map(|score| width(score, step, cx))
            .fold(0., f32::max);
        let named = self.wide - end - 16. - score - 12. - Self::BADGE - 8.;
        let line = |side: &Party| {
            div()
                .h(s.at(Self::LINE))
                .flex()
                .items_center()
                .gap(s.at(8.))
                .child(badge(side, Self::BADGE, &look, s))
                .child(
                    say(
                        fit(&side.name, step, named, 1, cx),
                        step,
                        1,
                        side.ink(&look),
                        s,
                    )
                    .flex_1(),
                )
                .children(side.score.clone().map(|score| {
                    say(score, step, 1, side.ink(&look), s)
                        .flex_none()
                        .figures()
                }))
        };
        let quiet = |words: SharedString| {
            div()
                .h(s.at(Self::LINE))
                .flex()
                .items_center()
                .justify_end()
                .child(say(words, text::small(), 1, look.ink.tertiary, s))
        };
        ground(self.shelf, &look, s)
            .flex()
            .gap(s.at(16.))
            .px(s.at(PAD))
            .py(s.at(Self::ROOM))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .children(self.sides.iter().map(line)),
            )
            .child(
                div()
                    .flex_none()
                    .w(s.at(end))
                    .child(quiet(self.day))
                    .child(quiet(self.state)),
            )
    }
}
