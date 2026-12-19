//! A window in small, to choose how windows look by looking.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{Handler, Held, Touch, Typed};
use crate::material::{focus_ring, Edge, Lit, Reach, Relief};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Depth, Look, Mode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    System,
    Light,
    Dark,
}

#[derive(IntoElement)]
pub struct SceneCard {
    id: ElementId,
    scene: Scene,
    name: SharedString,
    chosen: bool,
    press: Option<Handler>,
}

impl SceneCard {
    pub fn new(
        id: impl Into<ElementId>,
        scene: Scene,
        name: impl Into<SharedString>,
        chosen: bool,
    ) -> Self {
        Self {
            id: id.into(),
            scene,
            name: name.into(),
            chosen,
            press: None,
        }
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

/// The whole small window in one look.
fn window(mode: Mode) -> Div {
    let look = Look::new(mode);
    let bar = |part: f32, ink| {
        div()
            .h(space::s4())
            .w(gpui::relative(part))
            .rounded(space::s2())
            .bg(ink)
    };
    let card = |ink: f32| {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .justify_end()
            .gap(space::s4())
            .p(space::s6())
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Control))
            .lit(radius::mark(), look.edge(Relief::Level, Reach::Control))
            .child(bar(ink, look.ink.secondary.opacity(0.5)))
            .child(bar(ink * 0.6, look.ink.faint))
    };
    div()
        .flex()
        .size_full()
        .bg(look.tone.material)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(size::control_l())
                .gap(space::s6())
                .p(space::s8())
                .pt(space::s12())
                .child(bar(1., look.ink.secondary.opacity(0.5)))
                .child(bar(0.7, look.ink.faint))
                .child(bar(0.85, look.ink.faint)),
        )
        .child(
            div()
                .relative()
                .flex()
                .flex_1()
                .my(space::s4())
                .mr(space::s4())
                .gap(space::s6())
                .px(space::s8())
                .pt(space::s16() + space::s4())
                .pb(space::s8())
                .bg(look.tone.well)
                .lit(radius::mark(), look.edge(Relief::Level, Reach::Panel))
                .child(card(0.8))
                .child(card(0.6))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left(gpui::relative(0.22))
                        .w(gpui::relative(0.56))
                        .h(space::s8() + space::s2())
                        .rounded_b(radius::mark())
                        .bg(look.tone.overlay)
                        .shadow(look.shadow(Depth::Control)),
                ),
        )
}

impl RenderOnce for SceneCard {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), win, cx);
        let warm = touch.warm(win, cx);
        let rest = look.edge(Relief::Level, Reach::Panel);
        let edge = if self.chosen {
            Edge::closed(look.ink.primary.opacity(0.75), line::focus())
        } else {
            warm.edge(rest, rest.gain(look.edge.hover_gain), rest)
        };
        let scene = match self.scene {
            Scene::Light => window(Mode::Light),
            Scene::Dark => window(Mode::Dark),
            // One window, half of it in each.
            Scene::System => div()
                .relative()
                .size_full()
                .child(div().absolute().inset_0().child(window(Mode::Light)))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(gpui::relative(0.5))
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right_0()
                                .w(gpui::relative(2.))
                                .child(window(Mode::Dark)),
                        ),
                ),
        };
        let el = div()
            .id(self.id)
            .role(Role::RadioButton)
            .aria_label(self.name.clone())
            .aria_selected(self.chosen)
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(space::s8())
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(size::kept())
                    .child(
                        div()
                            .size_full()
                            .rounded(radius::groove())
                            .overflow_hidden()
                            .child(scene),
                    )
                    .child(crate::material::edge_layer(radius::groove(), edge))
                    .when(touch.shows_focus(win), |el| {
                        el.child(focus_ring(radius::groove(), &look))
                    }),
            )
            .child(
                div()
                    .step(text::label())
                    .text_color(if self.chosen {
                        look.ink.primary
                    } else {
                        look.ink.secondary
                    })
                    .child(self.name),
            );
        touch.wire(el, self.press)
    }
}
