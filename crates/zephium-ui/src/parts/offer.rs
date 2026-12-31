//! What a place could hold, before it does. Everything that isn't there yet is
//! drawn in one way, wherever it stands: as its own outline, in dashes. Where
//! something of the person's own fits, it lies in the outline already, and one
//! press keeps it.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::marks::pictured;
use super::{AppIcon, Handler, Held, Tooltip, Touch, Typed as _, Warm};
use crate::material::{focus_ring, mix};
use crate::tokens::{radius, size, space, text, ActiveLook as _, Look};

/// The dashes of something that isn't there yet, clearer under the pointer.
pub fn dashes(warm: Warm, look: &Look) -> Hsla {
    mix(look.ink.faint, look.ink.tertiary, 0.35 + 0.65 * warm.heat)
}

/// One thing that could stand here, and what a press makes of it.
#[derive(IntoElement)]
pub struct Offer {
    id: ElementId,
    lead: Option<AnyElement>,
    name: SharedString,
    /// Said after the name, in a slip of its own.
    known: SharedString,
    about: SharedString,
    does: SharedString,
    press: Option<Handler>,
}

impl Offer {
    /// `does` is said in a word, like "Keep" or "Add".
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        about: impl Into<SharedString>,
        does: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            lead: None,
            name: name.into(),
            known: SharedString::default(),
            about: about.into(),
            does: does.into(),
            press: None,
        }
    }
    /// What is understood of its name.
    pub fn known(mut self, known: impl Into<SharedString>) -> Self {
        self.known = known.into();
        self
    }
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Offer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let ink = mix(look.ink.name, look.ink.primary, warm.heat);
        let two = !self.about.is_empty();
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(
                format!("{} {} {}", self.does, self.name, self.known)
                    .trim()
                    .to_owned(),
            )
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .w_full()
            .min_h(size::control_l())
            .px(space::s8())
            .when(two, |el| el.py(space::s6()))
            .rounded(radius::groove())
            .border_1()
            .border_dashed()
            .border_color(dashes(warm, &look))
            .bg(look.fill.quiet.opacity(warm.heat * 0.6))
            .children(self.lead)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::s4())
                            .step(text::body())
                            .text_color(ink)
                            .child(div().min_w_0().one_line().child(self.name))
                            .when(!self.known.is_empty(), |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .px(space::s4())
                                        .rounded(radius::mark())
                                        .bg(look.fill.quiet)
                                        .child(self.known),
                                )
                            }),
                    )
                    .when(two, |el| {
                        el.child(
                            div()
                                .one_line()
                                .step(text::small())
                                .text_color(look.ink.tertiary)
                                .child(self.about),
                        )
                    }),
            )
            .when(!self.does.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .step(text::small())
                        .text_color(mix(look.ink.tertiary, look.ink.primary, warm.heat))
                        .child(self.does),
                )
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        touch.wire(el, self.press)
    }
}

/// A place that could be pinned: a tile in dashes with its icon in it.
#[derive(IntoElement)]
pub struct OfferTile {
    id: ElementId,
    icon: AppIcon,
    name: SharedString,
    width: Option<gpui::Length>,
    press: Option<Handler>,
}

impl OfferTile {
    pub fn new(id: impl Into<ElementId>, icon: AppIcon, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            name: name.into(),
            width: None,
            press: None,
        }
    }
    pub fn width(mut self, width: impl Into<gpui::Length>) -> Self {
        self.width = Some(width.into());
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for OfferTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let name = self.name;
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(name.clone())
            .tooltip(move |_, cx| Tooltip::new(name.clone()).view(cx))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(self.width.unwrap_or(size::control_l().into()))
            .h(size::control_l())
            .rounded(radius::groove())
            .border_1()
            .border_dashed()
            .border_color(dashes(warm, &look))
            .bg(look.fill.quiet.opacity(warm.heat * 0.6))
            .child(div().opacity(0.6 + 0.4 * warm.heat).child(pictured(
                self.icon,
                size::icon_l(),
                &look,
            )))
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        touch.wire(el, self.press)
    }
}
