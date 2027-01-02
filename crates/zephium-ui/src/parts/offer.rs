//! What a place could hold, before it does: something of the person's own, or
//! an example that looks as the thing itself will. One press makes it so.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, App, ElementId, Hsla, InteractiveElement as _, IntoElement,
    ParentElement, RenderImage, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled, Window,
};

use super::marks::pictured;
use super::{AppIcon, Handler, Held, Tooltip, Touch, Typed as _, Warm};
use crate::material::{edge_layer, focus_ring, mix, Reach, Relief};
use crate::tokens::{radius, size, space, text, ActiveLook as _, Depth, Look};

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
    marks: Vec<Arc<RenderImage>>,
    raised: bool,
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
            marks: Vec::new(),
            raised: false,
            press: None,
        }
    }
    /// What is understood of its name.
    pub fn known(mut self, known: impl Into<SharedString>) -> Self {
        self.known = known.into();
        self
    }
    /// The pictures of where it comes from, each a little over the one before.
    pub fn marks(mut self, marks: Vec<Arc<RenderImage>>) -> Self {
        self.marks = marks;
        self
    }
    /// The one thing here to press, so it lies on a piece of its own.
    pub fn raised(mut self) -> Self {
        self.raised = true;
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
            .map(|el| match self.raised {
                true => el
                    .p(space::s12())
                    .gap(space::s12())
                    .bg(mix(look.raised.tile, look.raised.tile_hover, warm.heat))
                    .shadow(look.shadow(Depth::Control))
                    .child(edge_layer(
                        radius::groove(),
                        look.edge(Relief::Raised, Reach::Control),
                    )),
                false => el.bg(look.fill.quiet.opacity(warm.heat)),
            })
            .children(self.lead)
            .when(!self.marks.is_empty(), |el| el.child(lapped(self.marks)))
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

/// Icons that lie over each other a little.
fn lapped(marks: Vec<Arc<RenderImage>>) -> impl IntoElement {
    let marks = marks.into_iter().enumerate().map(|(n, mark)| {
        img(mark)
            .size(size::icon_l() + space::s4())
            .when(n > 0, |el| el.ml(-space::s8()))
    });
    div().flex().flex_none().children(marks)
}

/// A place that could be pinned: a flat tile with its icon in it.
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
            .bg(look.fill.quiet.opacity(0.7 + 0.3 * warm.heat))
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
