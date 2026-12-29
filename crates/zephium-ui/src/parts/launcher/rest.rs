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
use crate::tokens::{size, space, text, ActiveLook};

/// A page they were at, by how it looks.
#[derive(IntoElement)]
pub struct Place {
    pub id: ElementId,
    pub face: Face,
    pub name: SharedString,
    pub chosen: bool,
    pub over: Handler,
    pub press: Handler,
}

impl Place {
    /// The most of them beside each other.
    pub const MANY: usize = 3;

    pub fn height() -> Pixels {
        size::launcher_place().1 + space::s8() + text::label().line
    }

    /// What lies between two of them, so that all have the whole width.
    pub fn gap() -> Pixels {
        let (all, many) = (Self::MANY as f32, (Self::MANY - 1) as f32);
        let wide = size::launcher() - size::launcher_in() * 2.;
        (wide - size::launcher_place().0 * all) / many
    }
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
            .w(size::launcher_place().0)
            .gap(space::s8())
            .child(
                div()
                    .relative()
                    .h(size::launcher_place().1)
                    .rounded(inner())
                    .child(self.face)
                    .when(self.chosen, |el| el.child(focus_ring(inner(), &look))),
            )
            .child(
                div()
                    .w_full()
                    .px(space::s8())
                    .step(text::label())
                    .text_color(if self.chosen {
                        look.ink.primary
                    } else {
                        look.ink.name
                    })
                    .one_line()
                    .child(self.name),
            )
            .on_mouse_move(move |_, window, cx| over(window, cx));
        touch.wire(el, Some(self.press))
    }
}

/// Apps beside each other, three under each page and one for each number key.
/// What the chosen one is called stands in the line.
#[derive(IntoElement)]
pub struct Apps {
    /// Each with its icon, once that was read.
    pub apps: Vec<(SharedString, Option<Arc<gpui::RenderImage>>)>,
    pub chosen: Option<usize>,
    pub over: Changed<usize>,
    pub press: Changed<usize>,
}

impl Apps {
    pub const MANY: usize = 9;

    pub fn height() -> Pixels {
        size::launcher_app() + space::s8() * 2.
    }
}

impl RenderOnce for Apps {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let side = size::launcher_app();
        let (chosen, over, press) = (self.chosen, self.over, self.press);
        let apps = self.apps.into_iter().take(Self::MANY).enumerate();
        let apps: Vec<_> = apps
            .map(|(i, (name, picture))| {
                let id = ElementId::from(("launcher-app", i));
                let touch = Touch::new(&id, Held::default(), window, cx).part();
                let on = chosen == Some(i);
                let (over, press) = (over.clone(), press.clone());
                let el = div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(name)
                    .aria_selected(on)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(Self::height())
                    .rounded(inner())
                    .when(on, |el| el.bg(look.fill.slip))
                    .child(match picture {
                        Some(picture) => icon(picture, side),
                        None => div().size(side),
                    })
                    .on_mouse_move(move |_, window, cx| over(i, window, cx));
                touch.wire(
                    el,
                    Some(std::rc::Rc::new(
                        move |window: &mut Window, cx: &mut App| press(i, window, cx),
                    )),
                )
            })
            .collect();
        div()
            .flex()
            .flex_none()
            .w_full()
            .px(size::launcher_in())
            .children(
                apps.into_iter()
                    .map(|app| div().flex().flex_1().justify_center().child(app)),
            )
    }
}
