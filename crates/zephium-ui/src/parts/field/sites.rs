//! Sites a search can go straight to: a strip of their marks, and the chosen
//! one standing before the words.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderImage, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::material::focus_ring;
use crate::parts::slip::Ground;
use crate::parts::{Changed, Handler, Held, Place, Slip, Tooltip, Touch, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Look};

/// A site by its name and its mark.
#[derive(Clone)]
pub struct Site {
    pub name: SharedString,
    pub mark: Option<Arc<RenderImage>>,
}

impl Site {
    /// Its mark `side` large, or the first letter of its name.
    pub fn draw(&self, side: Pixels, look: &Look) -> AnyElement {
        match &self.mark {
            Some(mark) => img(mark.clone())
                .flex_none()
                .size(side)
                .rounded(radius::mark() * 0.7)
                .into_any_element(),
            None => initial(&self.name, side, look).into_any_element(),
        }
    }
}

/// The first letter of what has no picture, on a quiet square.
pub fn initial(name: &str, side: Pixels, look: &Look) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(side)
        .rounded(side * 0.25)
        .bg(look.fill.quiet_on)
        .step(text::label())
        .text_size(side * 0.62)
        .line_height(side)
        .text_color(look.ink.secondary)
        .child(crate::parts::marks::first_letter(name))
}

/// Where a search can go, one press each. A quiet slip lies under the chosen
/// one.
#[derive(IntoElement)]
pub struct Sites {
    sites: Vec<Site>,
    chosen: Option<usize>,
    press: Changed<usize>,
}

impl Sites {
    pub fn new(
        sites: Vec<Site>,
        chosen: Option<usize>,
        press: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            sites,
            chosen,
            press: Rc::new(press),
        }
    }
}

impl RenderOnce for Sites {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let place = Place::default();
        let side = size::control_m();
        let seats: Vec<_> = self
            .sites
            .into_iter()
            .enumerate()
            .map(|(i, site)| {
                let touch = Touch::new(&("site", i).into(), Held::default(), window, cx).part();
                let here = self.chosen == Some(i);
                let warm = touch.warm(window, cx);
                let tip = Tooltip::new(format!("Search {}", site.name));
                let press = self.press.clone();
                // At rest they step back behind the words.
                let quiet = if here { 1. } else { 0.72 + warm.heat * 0.28 };
                let el = div()
                    .id(("site", i))
                    .role(Role::Button)
                    .aria_label(format!("Search {}", site.name))
                    .aria_selected(here)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(side)
                    .rounded(radius::groove())
                    .bg(warm.tone(
                        gpui::transparent_black(),
                        look.fill.quiet_hover,
                        look.fill.quiet_pressed,
                    ))
                    .when(here, |el| el.child(place.here(i as u128)))
                    .child(
                        div()
                            .relative()
                            .opacity(quiet)
                            .child(site.draw(size::mark(), &look)),
                    )
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(radius::groove(), &look))
                    })
                    .tooltip(move |_, cx| tip.clone().view(cx));
                touch.wire(el, Some(Rc::new(move |window, cx| press(i, window, cx))))
            })
            .collect();
        div()
            .relative()
            .flex()
            .flex_none()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(Slip::new("sites", &place, radius::groove()).ground(Ground::Window)),
            )
            .children(seats)
    }
}

/// The site the words go to, before them on the line. A press sends them
/// everywhere again.
#[derive(IntoElement)]
pub struct Token {
    name: SharedString,
    press: Handler,
}

impl Token {
    pub fn new(
        name: impl Into<SharedString>,
        press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            press: Rc::new(press),
        }
    }
}

impl RenderOnce for Token {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&"site-token".into(), Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let el = div()
            .id("site-token")
            .role(Role::Button)
            .aria_label(format!("Searching {}. Search everywhere", self.name))
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s4())
            .h(size::control_s())
            .pl(space::s8())
            .pr(space::s6())
            .rounded(radius::row())
            .bg(warm.tone(
                look.fill.quiet,
                look.fill.quiet_hover,
                look.fill.quiet_pressed,
            ))
            .step(text::label())
            .text_color(look.ink.primary)
            .child(self.name)
            .child(
                Glyph::new(Sign::Close)
                    .size(text::caption().size)
                    .color(look.ink.tertiary),
            );
        touch.wire(el, Some(self.press))
    }
}
