//! The foot of the piece: the places of the app, always there and always in
//! the same order, and at the right what Return does with what is chosen.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, App, InteractiveElement, IntoElement, ParentElement, Pixels, RenderImage, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::row::deeds;
use super::{glass, Do};
use crate::parts::{Handler, Held, Pointer, Touch, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text};

/// What it begins with: a sign, or the one who works there.
pub enum TabLead {
    Sign(Sign),
    Who(Arc<RenderImage>),
}

/// One of the places.
#[derive(IntoElement)]
pub struct Tab {
    pub id: &'static str,
    pub name: SharedString,
    pub lead: TabLead,
    /// Which one it is.
    pub nth: usize,
    /// It is open.
    pub on: bool,
    /// Its key is held, so it shows its number.
    pub held: bool,
    pub press: Handler,
}

impl RenderOnce for Tab {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = glass(cx);
        let touch = Touch::new(&self.id.into(), Held::default(), window, cx);
        let near = touch.pointer(cx) != Pointer::Away;
        let ink = match (self.on, near || self.held) {
            (true, _) => look.ink.primary,
            (_, true) => look.ink.name,
            _ => look.ink.tertiary,
        };
        let lead = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(size::icon_m());
        let el = div()
            .id(self.id)
            .role(Role::Tab)
            .aria_label(self.name.clone())
            .aria_selected(self.on)
            .flex()
            .flex_none()
            .items_center()
            .h(size::control_m())
            .px(space::s8())
            .gap(space::s6())
            .rounded_full()
            .step(text::body())
            .text_color(ink)
            .when(self.on, |el| el.bg(look.fill.slip))
            .child(if self.held {
                lead.figures().child(self.nth.to_string())
            } else {
                match self.lead {
                    TabLead::Sign(sign) => {
                        lead.child(Glyph::new(sign).size(size::icon_m()).color(ink))
                    }
                    TabLead::Who(who) => {
                        lead.child(img(who).flex_none().size(size::icon_l()).opacity(ink.a))
                    }
                }
            })
            .child(self.name);
        touch.wire(el, Some(self.press))
    }
}

#[derive(IntoElement)]
pub struct Dock {
    pub tabs: Vec<Tab>,
    /// Tab leads through them.
    pub turns: bool,
    /// What Return does.
    pub does: Option<Do>,
    pub held: bool,
}

impl Dock {
    pub fn height() -> Pixels {
        size::launcher_dock()
    }
}

impl RenderOnce for Dock {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let turns = self.turns && !self.tabs.is_empty();
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .items_center()
            .h(Self::height())
            .pl(size::launcher_in())
            .pr(size::launcher_in())
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .items_center()
                    .children(self.tabs)
                    .when(turns, |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .h(size::icon_l())
                                .ml(space::s8())
                                .px(space::s6())
                                .rounded(radius::badge())
                                .bg(glass(cx).fill.quiet)
                                .step(text::caption())
                                .text_color(glass(cx).ink.tertiary)
                                .child("Tab"),
                        )
                    }),
            )
            .child(deeds(self.does.into_iter().collect(), self.held))
    }
}
