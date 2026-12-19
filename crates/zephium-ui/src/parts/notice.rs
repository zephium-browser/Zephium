//! Something said over the window in one line, with what can be done about it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, AnyElement, App, Bounds, ElementId, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::flyout::{stands, Spot};
use super::{Button, ButtonKind, ButtonSize, Handler, Tone, Typed};
use crate::material::{Lit, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth};

/// Lies over something and says so to the pages, which are drawn by the
/// system and must leave the place free. Its parent must be `relative`.
pub fn covers(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> AnyElement {
    let spot: Spot = window
        .use_keyed_state(id, cx, |_, _| {
            let spot = Rc::new(Cell::new(Bounds::default()));
            stands(&spot);
            spot
        })
        .read(cx)
        .clone();
    canvas(move |bounds, _, _| spot.set(bounds), |_, (), _, _| {})
        .absolute()
        .size_full()
        .into_any_element()
}

/// One line over the window. It stays until it is answered or its cause has
/// gone; nothing here goes away by the clock.
#[derive(IntoElement)]
pub struct Notice {
    id: ElementId,
    words: SharedString,
    sign: Option<(Sign, Tone)>,
    act: Option<(SharedString, Handler)>,
    close: Option<Handler>,
}

impl Notice {
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            words: words.into(),
            sign: None,
            act: None,
            close: None,
        }
    }
    pub fn sign(mut self, sign: Sign, tone: Tone) -> Self {
        self.sign = Some((sign, tone));
        self
    }
    /// The one thing that helps.
    pub fn act(
        mut self,
        name: impl Into<SharedString>,
        press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.act = Some((name.into(), Rc::new(press)));
        self
    }
    pub fn on_close(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.close = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Notice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let covers = covers((self.id.clone(), "covers"), window, cx);
        let look = cx.look();
        let pressed = self.act.is_some() || self.close.is_some();
        let end = if pressed { space::s8() } else { space::s16() };
        div()
            .id(self.id)
            .role(Role::Alert)
            .aria_label(self.words.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s12())
            .max_w_full()
            .h(size::control_l() + space::s8())
            .pl(space::s16())
            .pr(end)
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
            .occlude()
            .child(covers)
            .children(
                self.sign.map(|(sign, tone)| {
                    Glyph::new(sign).size(size::icon_m()).color(tone.ink(&look))
                }),
            )
            .child(
                div()
                    .min_w_0()
                    .one_line()
                    .step(text::body())
                    .text_color(look.ink.primary)
                    .child(self.words),
            )
            .when_some(self.act, |el, (name, press)| {
                el.child(
                    Button::new("act", name)
                        .size(ButtonSize::Small)
                        .on_press(move |window, cx| press(window, cx)),
                )
            })
            .when_some(self.close, |el, press| {
                el.child(
                    Button::icon("close", Sign::Close, "Close")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(move |window, cx| press(window, cx)),
                )
            })
    }
}
