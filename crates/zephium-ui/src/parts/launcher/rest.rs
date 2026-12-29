//! What is there before anything is typed: where the person was, and the apps
//! they are likely to want.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use std::sync::Arc;

use super::{face::icon, inner, Face};
use crate::material::focus_ring;
use crate::parts::{Changed, Handler, Held, Touch, Typed};
use crate::tokens::{radius, size, space, text, ActiveLook};

/// A page they were at, by how it looks.
#[derive(IntoElement)]
pub struct Place {
    pub id: ElementId,
    pub face: Face,
    pub name: SharedString,
    pub about: SharedString,
    pub chosen: bool,
    pub over: Handler,
    pub press: Handler,
}

impl RenderOnce for Place {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let over = self.over;
        let el = div()
            .id(self.id)
            .role(Role::Link)
            .aria_label(self.name.clone())
            .aria_selected(self.chosen)
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(size::launcher_face().0)
            .gap(space::s8())
            .child(
                div()
                    .relative()
                    .rounded(inner())
                    .child(self.face)
                    .when(self.chosen, |el| el.child(focus_ring(inner(), &look))),
            )
            .child(
                div()
                    .flex()
                    .w_full()
                    .gap(space::s8())
                    .child(
                        div()
                            .min_w_0()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .one_line()
                            .child(self.name),
                    )
                    .when(!self.about.is_empty(), |el| {
                        el.child(
                            div()
                                .flex_none()
                                .step(text::body())
                                .text_color(look.ink.tertiary)
                                .child(self.about),
                        )
                    }),
            )
            .on_mouse_move(move |_, window, cx| over(window, cx));
        touch.wire(el, Some(self.press))
    }
}

/// Apps in rows of [`Apps::MANY`]. The one that is chosen has its name below
/// it: the place for that is always there.
#[derive(IntoElement)]
pub struct Apps {
    /// Each with its icon, once that was read.
    pub apps: Vec<(SharedString, Option<Arc<gpui::RenderImage>>)>,
    /// The key that means the first ones, while a key for that is held. The
    /// number goes after it.
    pub keys: Option<SharedString>,
    pub chosen: Option<usize>,
    pub over: Changed<usize>,
    pub press: Changed<usize>,
}

impl Apps {
    pub const MANY: usize = 8;

    /// One row of them with its names.
    pub fn height() -> Pixels {
        size::launcher_app() + space::s6() + text::small().line
    }
}

impl RenderOnce for Apps {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let side = size::launcher_app();
        let wide = size::launcher() - size::launcher_edge() * 2.;
        let between = (wide - side * Self::MANY as f32) / (Self::MANY - 1) as f32;
        let chosen = self.chosen;
        let (over, press) = (self.over, self.press);
        let mut rows = Vec::new();
        let mut all = self.apps.into_iter().enumerate().peekable();
        while all.peek().is_some() {
            let row: Vec<_> = all
                .by_ref()
                .take(Self::MANY)
                .map(|(i, (name, picture))| {
                    let id = ElementId::from(("launcher-app", i));
                    let touch = Touch::new(&id, Held::default(), window, cx).part();
                    let on = chosen == Some(i);
                    let (over, press) = (over.clone(), press.clone());
                    let out = space::s6();
                    let keys = self.keys.as_ref().filter(|_| i < 9);
                    let keys = keys.map(|keys| SharedString::from(format!("{keys}{}", i + 1)));
                    let label = keys.or_else(|| on.then(|| name.clone()));
                    let el = div()
                        .id(id)
                        .role(Role::Button)
                        .aria_label(name.clone())
                        .aria_selected(on)
                        .relative()
                        .flex_none()
                        .w(side)
                        .h(Self::height())
                        .when(on, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .left(-out)
                                    .top(-out)
                                    .size(side + out * 2.)
                                    .rounded(radius::window())
                                    .bg(look.fill.slip),
                            )
                        })
                        .child(match picture {
                            Some(picture) => icon(picture, side),
                            None => div().size(side),
                        })
                        .children(label.map(|label| {
                            // It is centred, and stays on the piece.
                            let step = text::small();
                            let mut run = window.text_style().to_run(label.len());
                            run.font.weight = gpui::FontWeight(step.weight);
                            let line = window.text_system().shape_line(
                                label.clone(),
                                step.size,
                                &[run],
                                None,
                            );
                            let room = size::launcher_edge() - space::s8();
                            let mut left = (side - line.width) / 2.;
                            if i % Self::MANY == 0 {
                                left = left.max(-room);
                            } else if i % Self::MANY == Self::MANY - 1 {
                                left = left.min(side + room - line.width);
                            }
                            div()
                                .absolute()
                                .bottom_0()
                                .left(left)
                                .step(step)
                                .whitespace_nowrap()
                                .text_color(if on {
                                    look.ink.primary
                                } else {
                                    look.ink.secondary
                                })
                                .child(label)
                        }))
                        .on_mouse_move(move |_, window, cx| over(i, window, cx));
                    touch.wire(
                        el,
                        Some(std::rc::Rc::new(
                            move |window: &mut Window, cx: &mut App| press(i, window, cx),
                        )),
                    )
                })
                .collect();
            rows.push(div().flex().gap(between).children(row));
        }
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(space::s16())
            .px(size::launcher_edge())
            .children(rows)
    }
}
