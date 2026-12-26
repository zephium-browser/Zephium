//! A window in small, to choose how windows look by looking.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::menu::Tooltip;
use super::{Handler, Held, Touch, Typed};
use crate::material::{focus_ring, Edge, Lit, Reach, Relief};
use crate::recipe::{Corners, Density, Light, Pattern, Recipe};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Depth, Look, Mode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Theme(Recipe),
    Pattern(Pattern),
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
fn canvas(pattern: Pattern, look: Look) -> Div {
    div().relative().size_full().bg(look.tone.well).child(
        gpui::canvas(
            |_, _, _| (),
            move |at, _, win, _| {
                super::ground::paint_pattern(
                    at,
                    gpui::Point::default(),
                    f32::from(size::grid()) / 3.,
                    1.,
                    pattern,
                    look.grid,
                    win,
                );
            },
        )
        .absolute()
        .inset_0(),
    )
}

fn window(recipe: Recipe, active: Look, cx: &App) -> Div {
    let mut look = Look::new(match recipe.appearance {
        Light::Dark => Mode::Dark,
        Light::Light => Mode::Light,
        Light::System => active.mode,
    });
    recipe.apply(&mut look, crate::theme::high_contrast(cx));
    let corner = match recipe.corners {
        Corners::Small => space::s2(),
        Corners::Medium => space::s4(),
        Corners::Round => space::s6(),
    };
    let gap = match recipe.density {
        Density::Compact => space::s4(),
        Density::Regular => space::s6(),
        Density::Spacious => space::s8(),
    };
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
            .lit(corner, look.edge(Relief::Level, Reach::Control))
            .child(bar(ink, look.ink.secondary.opacity(0.5)))
            .child(bar(ink * 0.6, look.ink.faint))
    };
    div()
        .flex()
        .size_full()
        .rounded(radius::groove())
        .bg(look.tone.material)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(gpui::relative(0.23))
                .gap(space::s6())
                .p(space::s8())
                .pt(space::s12())
                .child(bar(1., look.accent.solid))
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
                .gap(gap)
                .px(gap)
                .pt(space::s16() + space::s4())
                .pb(space::s8())
                .overflow_hidden()
                .child(
                    canvas(recipe.pattern, look)
                        .rounded(corner)
                        .absolute()
                        .inset_0(),
                )
                .lit(corner, look.edge(Relief::Level, Reach::Panel))
                .child(card(0.8))
                .child(card(0.6))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left(gpui::relative(0.22))
                        .w(gpui::relative(0.56))
                        .h(space::s8() + space::s2())
                        .rounded_b(corner)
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
        let theme = matches!(self.scene, Scene::Theme(_));
        let pattern = matches!(self.scene, Scene::Pattern(_));
        let scene = match self.scene {
            Scene::Theme(r) => window(r, look, cx),
            Scene::Pattern(p) => canvas(p, look).rounded(radius::groove()),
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
            .gap(space::s4())
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(if pattern {
                        size::control_l()
                    } else {
                        size::kept() * 0.72
                    })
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
                    .w_full()
                    .h(size::control_s())
                    .flex()
                    .items_center()
                    .gap(space::s4())
                    .when(theme, |el| el.pr(size::control_s()))
                    .when(pattern, |el| el.justify_center())
                    .when(self.chosen, |el| {
                        el.child(
                            Glyph::new(Sign::Tick)
                                .size(size::icon_s())
                                .color(look.ink.primary),
                        )
                    })
                    .step(if pattern {
                        text::small()
                    } else {
                        text::label()
                    })
                    .text_color(if self.chosen {
                        look.ink.primary
                    } else {
                        look.ink.secondary
                    })
                    .child(div().min_w_0().one_line().child(self.name)),
            );
        touch.wire(el, self.press)
    }
}

/// A small picture to choose, named by a help tag.
#[derive(IntoElement)]
pub struct PictureTile {
    id: ElementId,
    name: SharedString,
    chosen: bool,
    picture: Option<gpui::AnyElement>,
    press: Option<Handler>,
}

impl PictureTile {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, chosen: bool) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            chosen,
            picture: None,
            press: None,
        }
    }
    pub fn child(mut self, picture: impl IntoElement) -> Self {
        self.picture = Some(picture.into_any_element());
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for PictureTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let side = size::control_l() + space::s16() + space::s6();
        let round = radius::groove();
        let help = Tooltip::new(self.name.clone());
        let el = div()
            .id(self.id)
            .role(Role::RadioButton)
            .aria_label(self.name)
            .aria_selected(self.chosen)
            .relative()
            .flex_none()
            .size(side)
            .flex()
            .items_center()
            .justify_center()
            .rounded(round)
            .bg(if self.chosen {
                look.fill.slip
            } else {
                look.fill.quiet.opacity(warm.heat)
            })
            .children(self.picture)
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(round, &look))
            })
            .tooltip(move |_, cx| help.clone().view(cx));
        touch.wire(el, self.press)
    }
}

/// One of a few words under a picture, that say what is shown.
#[derive(IntoElement)]
pub struct Word {
    id: ElementId,
    word: SharedString,
    chosen: bool,
    held: Held,
    press: Option<Handler>,
}

super::held!(Word);

impl Word {
    pub fn new(id: impl Into<ElementId>, word: impl Into<SharedString>, chosen: bool) -> Self {
        Self {
            id: id.into(),
            word: word.into(),
            chosen,
            held: Held::default(),
            press: None,
        }
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Word {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let warm = touch.warm(window, cx);
        let ink = if self.chosen {
            look.ink.primary
        } else {
            look.ink
                .tertiary
                .blend(look.ink.primary.opacity(warm.heat * 0.6))
        };
        let round = size::control_s() / 2.;
        let el = div()
            .id(self.id)
            .role(Role::RadioButton)
            .aria_label(self.word.clone())
            .aria_selected(self.chosen)
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .h(size::control_s())
            .px(space::s8())
            .rounded(round)
            .when(self.chosen, |el| el.bg(look.fill.slip))
            .step(text::small())
            .text_color(ink)
            .when(self.held.disabled, |el| {
                el.opacity(crate::tokens::opacity::disabled())
            })
            .child(self.word)
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(round, &look))
            });
        touch.wire(el, self.press)
    }
}

/// A colour choice whose mark stays legible against either a light or a dark swatch.
#[derive(IntoElement)]
pub struct Swatch {
    accent: crate::recipe::Accent,
    chosen: bool,
    press: Handler,
}

impl Swatch {
    pub fn new(
        accent: crate::recipe::Accent,
        chosen: bool,
        press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            accent,
            chosen,
            press: Rc::new(press),
        }
    }
}

impl RenderOnce for Swatch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let id = ElementId::from(("accent", self.accent as usize));
        let touch = Touch::new(&id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let ink = crate::tokens::accent_colour(self.accent, None, look.is_dark());
        let dot = size::control_s();
        let el = div()
            .id(id)
            .role(Role::RadioButton)
            .aria_label(self.accent.label())
            .aria_selected(self.chosen)
            .relative()
            .size(dot)
            .flex()
            .items_center()
            .justify_center()
            .bg(ink)
            .lit(
                dot / 2.,
                look.edge(Relief::Raised, Reach::Control)
                    .gain(1. + warm.heat),
            )
            .when(self.chosen, |el| {
                el.child(
                    Glyph::new(Sign::Tick)
                        .size(size::icon_s())
                        .color(look.tone.well),
                )
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(dot / 2., &look))
            });
        touch.wire(el, Some(self.press))
    }
}
