//! The coming days with one of them chosen, and the time where there is one.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled, Window,
};

use crate::material::{focus_ring, Lit as _, Reach, Relief};
use crate::parts::{Changed, Held, Touch, Typed};
use crate::tokens::{radius, size, space, text, ActiveLook};

#[derive(IntoElement)]
pub struct Days {
    /// "T" and "29", and how it is said in full.
    pub days: Vec<[SharedString; 3]>,
    pub chosen: Option<usize>,
    /// The time, or a day that isn't among these.
    pub says: SharedString,
    /// It is a time.
    pub loud: bool,
    pub press: Changed<usize>,
}

impl RenderOnce for Days {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (wide, high) = size::launcher_day();
        let (chosen, press) = (self.chosen, self.press);
        let days = self.days.into_iter().enumerate();
        let days: Vec<_> = days
            .map(|(i, [name, day, whole])| {
                let on = chosen == Some(i);
                let touch = Touch::new(&("launcher-day", i).into(), Held::default(), window, cx);
                let near = touch.pointer(cx) != crate::parts::Pointer::Away;
                let press = press.clone();
                let el = div()
                    .id(("launcher-day", i))
                    .role(Role::RadioButton)
                    .aria_label(whole)
                    .aria_selected(on)
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .gap(space::s2())
                    .w(wide)
                    .h(high)
                    .rounded(radius::groove())
                    .when(on, |el| {
                        el.bg(look.fill.quiet_hover)
                            .lit(radius::groove(), look.edge(Relief::Sheet, Reach::Control))
                    })
                    .when(near && !on, |el| el.bg(look.fill.quiet))
                    .child(
                        div()
                            .step(text::small())
                            .text_color(if on {
                                look.ink.secondary
                            } else {
                                look.ink.tertiary
                            })
                            .child(name),
                    )
                    .child(
                        div()
                            .step(text::reading())
                            .figures()
                            .text_color(if on {
                                look.ink.primary
                            } else {
                                look.ink.secondary
                            })
                            .child(day),
                    )
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(radius::groove(), &look))
                    });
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
            .flex_col()
            .items_center()
            .gap(space::s16())
            .child(div().flex().children(days))
            .when(!self.says.is_empty(), |el| {
                el.child(
                    div()
                        .step(if self.loud {
                            text::display()
                        } else {
                            text::reading()
                        })
                        .figures()
                        .text_color(if self.loud {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        })
                        .child(self.says),
                )
            })
    }
}
