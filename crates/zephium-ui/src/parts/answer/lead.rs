//! The answer itself: what it comes to, why, and the numbers it stands on.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use super::{fresh, words, Cite, Fresh, Scale, Trace};
use crate::material::{Lit, Reach, Relief};
use crate::parts::card::{frame, pane_corner};
use crate::parts::found::{Pane, Still};
use crate::parts::Typed as _;
use crate::tokens::{radius, space, text, ActiveLook, Depth};

/// The room inside the sheet.
pub const PAD: f32 = 24.;
const PICTURE: f32 = 232.;
/// What is left for words on the sheet at its usual width.
const ROOM: f32 = 472.;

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

/// The sheet with the answer on it. What stands under its words comes in as
/// it is.
#[derive(IntoElement)]
pub struct Lead {
    pub told: Told,
    pub picture: Still,
    /// The picture shows something else than the words now do.
    pub past: bool,
    pub under: Vec<AnyElement>,
    /// Told how high the words are, at their natural size.
    pub measure: Option<std::rc::Rc<std::cell::Cell<f32>>>,
    /// What can be done with the answer, at the sheet's foot.
    pub foot: Option<AnyElement>,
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

impl RenderOnce for Lead {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let bare = self.picture.is_none();
        let Told {
            asked,
            title,
            words: why,
            new,
            high,
            hold,
        } = self.told;
        // From further off only what it comes to is said, in the room all of
        // its words had, so nothing moves.
        let far = (0.19..0.45).contains(&s.0) && high > 0. && !title.is_empty();
        div()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .bg(look.tone.raised)
            .rounded(corner)
            .shadow(look.shadow(Depth::Card))
            .when(!bare, |el| {
                el.child(
                    div()
                        .flex_none()
                        .h(s.at(PICTURE))
                        .m(s.of(frame()))
                        .mb_0()
                        .when(self.past, |el| el.opacity(0.18))
                        .child(Pane {
                            still: self.picture,
                            corner: pane_corner(),
                            scale: s,
                        }),
                )
            })
            .child(
                div()
                    .px(s.at(PAD))
                    .pt(s.at(if bare { PAD } else { 18. }))
                    .pb(s.at(PAD))
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s16()))
                    .child(
                        div()
                            .rounded(s.of(radius::row()))
                            .bg(fresh(new, &look))
                            .mx(-s.of(space::s8()))
                            .px(s.of(space::s8()))
                            .flex()
                            .flex_col()
                            .gap(s.of(space::s8()))
                            .relative()
                            .when(hold, |el| el.min_h(s.at(high)))
                            .map(|el| {
                                if far {
                                    let mut near = text::title();
                                    near.size = px(12.);
                                    near.line = px(15.);
                                    let lines = (f32::from(s.at(high)) / 15.).max(1.) as usize;
                                    let ink = look.ink.primary;
                                    return el.h(s.at(high)).overflow_hidden().child(words(
                                        title,
                                        near,
                                        lines,
                                        ink,
                                        Scale(1.),
                                    ));
                                }
                                let (first, then) = (look.ink.primary, look.ink.secondary);
                                el.children(self.measure.map(|high| measured(high, s)))
                                    .when(!asked.is_empty(), |el| {
                                        let ink = look.ink.tertiary;
                                        el.child(words(asked, text::small(), 2, ink, s))
                                    })
                                    .when(!title.is_empty(), |el| {
                                        el.child(words(title, text::heading(), 4, first, s))
                                    })
                                    .when(!why.is_empty(), |el| {
                                        el.child(words(why, text::reading(), 14, then, s))
                                    })
                            }),
                    )
                    .children(self.under),
            )
            .children(self.foot.map(|foot| {
                div()
                    .border_t(crate::tokens::line::edge())
                    .border_color(super::rule(&look))
                    .child(foot)
            }))
            .lit(corner, look.edge(Relief::Raised, Reach::Panel))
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
    pub trace: Trace,
    pub scale: Scale,
}

impl RenderOnce for Figures {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        /// A number this long still stands large beside two others.
        const SHORT: usize = 11;
        let look = cx.look();
        let s = self.scale;
        let trace = self.trace;
        // One size for all of them, so none looks more important than it is.
        let short = self.items.iter().all(|f| f.value.chars().count() <= SHORT);
        let step = if short {
            text::heading()
        } else {
            text::title()
        };
        // Each takes the room it needs where all of them fit on one line.
        let each = self.items.iter().map(|f| {
            let name = super::wide(&f.name, text::small(), cx);
            super::wide(&f.value, step, cx).max(name)
        });
        let gaps = (self.items.len().max(1) - 1) as f32 * f32::from(space::s24());
        let one = self.items.len() <= 4 && each.sum::<f32>() + gaps <= ROOM;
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
