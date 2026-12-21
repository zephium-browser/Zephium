//! The thing a search is about: the largest card on the map, and its own
//! parts under it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, App, Div, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::{high, lines, mark, say, Pane, Scale, Source, Still};
use crate::material::{focus_ring, Lit, Reach, Relief};
use crate::parts::card::{frame, pane_corner, Hold};
use crate::parts::{Handler, Typed as _};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth, Look};

/// The height of its picture.
const PICTURE: f32 = 230.;
const PAD: f32 = 16.;
const FACT: f32 = 22.;
const FACT_NAME: f32 = 96.;
const WORDS: usize = 2;

#[derive(IntoElement)]
pub struct SubjectCard {
    pub name: SharedString,
    /// When present, the name labels this reading. Source and date follow it.
    pub value: Option<SharedString>,
    pub source: Source,
    pub words: SharedString,
    pub facts: Vec<(SharedString, SharedString)>,
    pub picture: Still,
    /// What is being done, or what went wrong, in place of the words.
    pub state: Option<SharedString>,
    /// What its button says and does.
    pub open: Option<(SharedString, Handler)>,
    pub hold: Hold,
    pub scale: Scale,
}

impl SubjectCard {
    fn heading(&self) -> crate::tokens::Step {
        if self.value.is_some() {
            text::small()
        } else {
            text::heading()
        }
    }

    fn inside(width: f32) -> f32 {
        width - PAD * 2.
    }

    /// Its height at its natural size, in a place `width` wide.
    pub fn height(&self, width: f32, cx: &App) -> f32 {
        let inside = Self::inside(width);
        let mut tall = PAD;
        if !self.picture.is_none() {
            tall += f32::from(frame()) + PICTURE;
        }
        tall += high(
            self.heading(),
            lines(&self.name, self.heading(), inside, 2, cx),
        );
        if let Some(value) = &self.value {
            tall += 4.
                + high(
                    text::display(),
                    lines(value, text::display(), inside, 2, cx),
                );
        }
        if !self.source.is_empty() {
            tall += 4. + high(text::small(), 1);
        }
        let words = self.state.as_ref().unwrap_or(&self.words);
        if !words.is_empty() {
            let n = lines(words, text::body(), inside, WORDS, cx);
            tall += 10. + high(text::body(), n);
        }
        if !self.facts.is_empty() {
            tall += 12. + FACT * self.facts.len() as f32;
        }
        if self.open.is_some() {
            tall += 14. + f32::from(size::control_m());
        }
        tall + PAD
    }
}

/// A button that grows with the canvas, drawn as the main button is.
fn open_button(words: SharedString, press: Handler, look: &Look, scale: Scale) -> impl IntoElement {
    let m = look.main;
    let round = scale.of(size::control_m() / 2.);
    div().flex().child(
        div()
            .id("open-subject")
            .role(Role::Button)
            .aria_label(words.clone())
            .flex()
            .items_center()
            .h(scale.of(size::control_m()))
            .px(scale.of(space::s16()))
            .rounded(round)
            .bg(m.top)
            .hover(move |s| s.bg(m.hover_top))
            .shadow(look.shadow(Depth::Control))
            .child(say(words, text::label(), 1, look.ink.on_ink, scale))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                press(window, cx);
            }),
    )
}

impl RenderOnce for SubjectCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let held = if self.hold.over {
            look.edge.hover_gain
        } else {
            1.
        };
        let fact = |(name, value): (SharedString, SharedString)| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(s.at(FACT))
                .child(
                    say(name, text::small(), 1, look.ink.tertiary, s)
                        .flex_none()
                        .w(s.at(FACT_NAME)),
                )
                .child(
                    say(value, text::body(), 1, look.ink.primary, s)
                        .figures()
                        .flex_1(),
                )
        };
        let heading = self.heading();
        let label = if self.value.is_some() {
            look.ink.secondary
        } else {
            look.ink.primary
        };
        let (words, ink) = match self.state {
            Some(state) => (state, look.ink.tertiary),
            None => (self.words, look.ink.secondary),
        };
        let below = div()
            .flex()
            .flex_col()
            .px(s.at(PAD))
            .pt(s.at(PAD))
            .child(say(self.name, heading, 2, label, s))
            .when_some(self.value, |el, value| {
                el.child(
                    div()
                        .pt(s.at(4.))
                        .child(say(value, text::display(), 2, look.ink.primary, s).figures()),
                )
            })
            .when(!self.source.is_empty(), |el| {
                el.child(div().pt(s.at(4.)).child(self.source.draw(&look, s)))
            })
            .when(!words.is_empty(), |el| {
                el.child(
                    div()
                        .pt(s.at(10.))
                        .child(say(words, text::body(), WORDS, ink, s)),
                )
            })
            .when(!self.facts.is_empty(), |el| {
                el.child(
                    div()
                        .pt(s.at(12.))
                        .children(self.facts.into_iter().map(fact)),
                )
            })
            .children(self.open.map(|(words, press)| {
                div()
                    .pt(s.at(14.))
                    .child(open_button(words, press, &look, s))
            }));
        let card: Div = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(look.tone.raised)
            .rounded(corner)
            .shadow(look.lifted(self.hold.lift))
            .when(!self.picture.is_none(), |el| {
                el.child(div().flex_none().px(s.of(frame())).pt(s.of(frame())).child(
                    div().h(s.at(PICTURE)).child(Pane {
                        still: self.picture,
                        corner: pane_corner(),
                        scale: s,
                    }),
                ))
            })
            .child(below);
        card.lit(corner, look.edge(Relief::Raised, Reach::Panel).gain(held))
            .when(self.hold.chosen, |el| el.child(focus_ring(corner, &look)))
    }
}

/// One part of the subject, such as its prices or its documents.
#[derive(IntoElement)]
pub struct PartRow {
    pub name: SharedString,
    /// The mark of another site, where it leads to one.
    pub icon: Option<std::sync::Arc<gpui::RenderImage>>,
    pub account: bool,
    pub lit: bool,
    pub focused: bool,
    pub scale: Scale,
}

impl PartRow {
    pub const HEIGHT: f32 = 28.;
}

impl RenderOnce for PartRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let ink = if self.lit {
            look.ink.primary
        } else {
            look.ink.secondary
        };
        let corner = s.of(radius::row());
        div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .gap(s.of(space::s8()))
            .px(s.of(space::s8()))
            .rounded(corner)
            .when(self.lit, |el| el.bg(look.fill.quiet))
            .when(self.account && self.icon.is_none(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(s.at(super::MARK))
                        .rounded(s.of(radius::mark()))
                        .bg(look.fill.quiet)
                        .child(say(
                            self.name.chars().take(1).collect::<String>(),
                            text::small(),
                            1,
                            ink,
                            s,
                        )),
                )
            })
            .children(self.icon.map(|icon| mark(icon, s)))
            .child(say(self.name, text::body(), 1, ink, s))
            .when(self.lit, |el| {
                el.child(div().flex_1()).child(
                    Glyph::new(Sign::Next)
                        .size(s.of(size::icon_s()))
                        .color(look.ink.tertiary),
                )
            })
            .when(self.focused, |el| el.child(focus_ring(corner, &look)))
            .top(px(0.))
    }
}
