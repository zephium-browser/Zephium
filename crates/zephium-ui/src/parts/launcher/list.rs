//! The list of what was copied, beside the chosen thing: narrow rows of one
//! height, by day. And the few kinds it can be narrowed to.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::corner;
use crate::parts::{Handler, Held, Pointer, Tooltip, Touch, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook};

/// One row. What a press and a second one do is for whoever shows it.
#[derive(IntoElement)]
pub struct Kept {
    pub id: ElementId,
    pub name: SharedString,
    /// Drawn [`size::control_s`] large.
    pub mark: AnyElement,
    pub end: Option<AnyElement>,
    pub chosen: bool,
    /// It is done with, and still there.
    pub over: bool,
}

impl Kept {
    /// Also of the days between them.
    pub fn height() -> Pixels {
        size::control_l()
    }
}

impl RenderOnce for Kept {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let near = touch.pointer(cx) != Pointer::Away;
        let el = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.name.clone())
            .aria_selected(self.chosen)
            .flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap(space::s8())
            .h(Self::height())
            .pl(space::s6())
            .pr(space::s8())
            .rounded(corner())
            .when(self.chosen, |el| el.bg(look.fill.slip))
            .when(near && !self.chosen, |el| el.bg(look.fill.quiet))
            .step(text::label())
            .text_color(if self.over {
                look.ink.tertiary
            } else {
                look.ink.primary
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(size::control_s())
                    .child(self.mark),
            )
            .child(div().flex_1().min_w_0().one_line().child(self.name))
            .children(self.end.map(|end| div().flex_none().child(end)));
        touch.wire(el, None)
    }
}

/// The day of the rows below it, as high as one of them.
#[derive(IntoElement)]
pub struct KeptDay(pub SharedString);

impl RenderOnce for KeptDay {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .w_full()
            .items_end()
            .h(Kept::height())
            .px(space::s8())
            .pb(space::s6())
            .step(text::caption())
            .text_color(cx.look().ink.tertiary)
            .child(self.0)
    }
}

/// One of the kinds, at the end of the line.
#[derive(IntoElement)]
pub struct Choice {
    pub id: ElementId,
    pub name: SharedString,
    pub sign: Sign,
    pub on: bool,
    pub press: Handler,
}

impl RenderOnce for Choice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let near = touch.pointer(cx) != Pointer::Away;
        let ink = match (self.on, near) {
            (true, _) => look.ink.primary,
            (_, true) => look.ink.secondary,
            _ => look.ink.tertiary,
        };
        let help = Tooltip::new(self.name.clone());
        let el = div()
            .id(self.id)
            .role(Role::RadioButton)
            .tooltip(move |_, cx| help.clone().view(cx))
            .aria_label(self.name)
            .aria_selected(self.on)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(size::control_m())
            .rounded(radius::row())
            .when(self.on, |el| el.bg(look.fill.slip))
            .child(Glyph::new(self.sign).size(size::icon_m()).color(ink));
        touch.wire(el, Some(self.press))
    }
}
