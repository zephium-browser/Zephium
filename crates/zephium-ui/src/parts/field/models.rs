//! Choosing who answers: the makers by their marks, their models, and how
//! hard the chosen one thinks.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, point, size as area, AccessibleAction, App, Bounds, Div, Entity,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, RenderOnce, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Input, InputState};

use super::under::{corner, pad};
use crate::maker::{Maker, MakerMark};
use crate::material::{focus_ring, Lit, Reach, Relief};
use crate::movement::Spring;
use crate::parts::slip::Ground;
use crate::parts::{release, Release};
use crate::parts::{
    Badge, Button, ButtonSize, Changed, Handler, Held, Place, Slider, Slip, Tone, Tooltip, Touch,
    Typed,
};
use crate::sign::{Glyph, Sign};
use crate::tokens::{motion, radius, size, space, text, ActiveLook};

/// Which models are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    /// Zephium's own choice, and the ones it recommends.
    Zephium,
    /// The ones the person keeps.
    Kept,
    Of(Maker),
}

impl Shelf {
    pub fn name(self) -> &'static str {
        match self {
            Self::Zephium => "Recommended",
            Self::Kept => "Favourites",
            Self::Of(maker) => maker.name(),
        }
    }
}

/// A model to choose.
#[derive(Clone)]
pub struct Model {
    pub maker: Maker,
    pub name: SharedString,
    pub about: Option<SharedString>,
    /// The plan it needs, when that is more than the person has.
    pub plan: Option<SharedString>,
    pub kept: bool,
    pub chosen: bool,
}

/// How hard the chosen model thinks.
#[derive(Clone)]
pub struct Thinking {
    /// How many steps there are; one or none when it sets its own pace.
    pub steps: usize,
    pub at: usize,
    pub name: SharedString,
    pub about: SharedString,
}

/// What stands in place of the models while there are none.
pub struct Without {
    pub title: SharedString,
    pub about: SharedString,
    /// What can be done about it.
    pub actions: Vec<Button>,
}

/// Something pressed, by its place in what was given.
pub type Pressed<T> = Changed<T>;

/// What a press on it does.
#[derive(Clone)]
pub struct Presses {
    pub shelf: Changed<Shelf>,
    pub pick: Changed<usize>,
    pub keep: Changed<usize>,
    pub over: Changed<usize>,
    pub think: Changed<usize>,
    pub settings: Handler,
}

#[derive(IntoElement)]
pub struct Models {
    pub shelves: Vec<Shelf>,
    pub shelf: Shelf,
    pub find: Entity<InputState>,
    /// Something is typed to find a model by.
    pub finding: bool,
    pub models: Vec<Model>,
    /// The row the keys or the pointer are on.
    pub at: usize,
    pub by_keys: bool,
    pub scroll: ScrollHandle,
    pub thinking: Option<Thinking>,
    pub without: Option<Without>,
    pub presses: Presses,
}

/// How many models are seen at once.
const SEEN: usize = 7;

fn seat() -> Pixels {
    size::control_l()
}

fn foot() -> Pixels {
    size::thinking() + space::s12() * 2.
}

fn head() -> Pixels {
    size::control_l() + space::s4()
}

impl Models {
    /// It keeps one height, whatever is listed.
    pub fn height() -> Pixels {
        pad() * 2. + head() + seat() * SEEN as f32 + foot()
    }

    /// The makers, one mark each, with a slip under the chosen one.
    fn rail(&self, window: &mut Window, cx: &mut App) -> Div {
        let look = cx.look();
        let place = Place::default();
        let corner = corner();
        let round = radius::inner(corner, space::s2());
        let shelf = self.shelf;
        let finding = self.finding;
        let seats: Vec<_> = self
            .shelves
            .iter()
            .enumerate()
            .map(|(i, of)| {
                let of = *of;
                let touch = Touch::new(&("shelf", i).into(), Held::default(), window, cx).part();
                let here = of == shelf && !finding;
                let warm = touch.warm(window, cx);
                let quiet = if here { 1. } else { 0.62 + warm.heat * 0.38 };
                let mark = match of {
                    Shelf::Kept => Glyph::new(Sign::Star)
                        .size(size::icon_l())
                        .color(look.ink.primary)
                        .into_any_element(),
                    Shelf::Zephium => MakerMark::new(Maker::Zephium)
                        .size(size::icon_l())
                        .into_any_element(),
                    Shelf::Of(maker) => MakerMark::new(maker)
                        .size(size::icon_l())
                        .into_any_element(),
                };
                let shelves = self.presses.shelf.clone();
                let tip = Tooltip::new(of.name());
                let el = div()
                    .id(("shelf", i))
                    .role(Role::Tab)
                    .aria_label(of.name())
                    .aria_selected(here)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(seat())
                    .rounded(round)
                    .when(here, |el| el.child(place.here(i as u128)))
                    .child(div().opacity(quiet).child(mark))
                    .tooltip(move |_, cx| tip.clone().view(cx));
                touch.wire(el, Some(Rc::new(move |window, cx| shelves(of, window, cx))))
            })
            .collect();
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .p(space::s2())
            .rounded(corner)
            .bg(look.fill.quiet)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(Slip::new("shelves", &place, round).ground(Ground::Menu)),
            )
            .children(seats)
    }

    /// How high it is while there is nothing to choose from.
    pub fn height_without() -> Pixels {
        size::site() * 0.72
    }

    fn line(&self, cx: &mut App) -> Div {
        let look = cx.look();
        let settings = self.presses.settings.clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(head())
            .pb(space::s4())
            .pl(space::s8() + space::s2())
            .child(
                Glyph::new(Sign::Search)
                    .size(size::icon_s())
                    .color(look.ink.tertiary),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .step(text::body())
                    .when(!self.finding, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .text_color(look.ink.tertiary)
                                .child("Find a model"),
                        )
                    })
                    .child(
                        Input::new(&self.find)
                            .appearance(false)
                            .px_0()
                            .py_0()
                            .h(text::body().line)
                            .text_size(text::body().size)
                            .aria_label("Find a model"),
                    ),
            )
            .child(
                Button::icon("model-settings", Sign::Settings, "Model settings")
                    .size(ButtonSize::Medium)
                    .on_press(move |window, cx| settings(window, cx)),
            )
    }

    fn rows(&self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let place = Place::default();
        let corner = corner();
        // A maker's own shelf needs no mark on every line.
        let marked = self.finding || !matches!(self.shelf, Shelf::Of(_));
        // The press that opened it may let go over a model.
        let armed = window
            .use_keyed_state("models-release", cx, |window, _| {
                Rc::new(Cell::new(Release::out_at(window.mouse_position())))
            })
            .read(cx)
            .clone();
        let rows: Vec<_> = self
            .models
            .iter()
            .enumerate()
            .map(|(i, model)| {
                let touch = Touch::new(&("model", i).into(), Held::default(), window, cx).part();
                let here = i == self.at;
                let (pick, over) = (self.presses.pick.clone(), self.presses.over.clone());
                let keep = self.presses.keep.clone();
                let needs = model.plan.is_some();
                let star = (here || model.kept).then(|| {
                    Button::icon(
                        ("keep-model", i),
                        if model.kept {
                            Sign::StarFull
                        } else {
                            Sign::Star
                        },
                        if model.kept {
                            "Remove from favourites"
                        } else {
                            "Add to favourites"
                        },
                    )
                    .size(ButtonSize::Small)
                    .on_press(move |window, cx| keep(i, window, cx))
                });
                let el = div()
                    .id(("model", i))
                    .role(Role::ListItem)
                    .aria_label(model.name.clone())
                    .aria_selected(model.chosen)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::s8())
                    .h(seat())
                    .pl(space::s8() + space::s2())
                    .pr(space::s8())
                    .rounded(corner)
                    .when(here, |el| el.child(place.here(i as u128)))
                    .when(!here, |el| {
                        el.on_mouse_move(move |_, window, cx| over(i, window, cx))
                    })
                    .when(marked, |el| {
                        el.child(
                            div()
                                .when(needs, |el| el.opacity(0.6))
                                .child(MakerMark::new(model.maker)),
                        )
                    })
                    .child(
                        div()
                            .flex_none()
                            .step(text::label())
                            .text_color(if needs {
                                look.ink.secondary
                            } else {
                                look.ink.primary
                            })
                            .child(model.name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .one_line()
                            .step(text::body())
                            .text_color(look.ink.tertiary)
                            .children(model.about.clone()),
                    )
                    // Keeping a model is not choosing it.
                    .children(star.map(|star| {
                        div()
                            .flex_none()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(star)
                    }))
                    .children(model.plan.clone().map(|plan| Badge::new(plan, Tone::Plain)))
                    .child(
                        div()
                            .flex_none()
                            .w(size::icon_m())
                            .when(model.chosen, |el| {
                                el.child(Glyph::new(Sign::Tick).color(look.ink.primary))
                            }),
                    );
                let take: Handler = Rc::new(move |window, cx| pick(i, window, cx));
                let said = take.clone();
                release::line(touch.wire(el, None), &armed, take)
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                        said(window, cx)
                    })
            })
            .collect();
        let none = rows.is_empty();
        div()
            .id("models")
            .role(Role::List)
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(
                        div().absolute().inset_0().child(
                            Slip::new("models-slip", &place, corner)
                                .ground(Ground::Menu)
                                .at_once(!self.by_keys),
                        ),
                    )
                    .children(rows),
            )
            .when(none, |el| {
                el.child(
                    div()
                        .px(space::s8() + space::s2())
                        .py(space::s8())
                        .step(text::body())
                        .text_color(look.ink.tertiary)
                        .child("No model has that name."),
                )
            })
    }

    fn foot(thinking: Thinking, think: Changed<usize>, window: &mut Window, cx: &mut App) -> Div {
        let look = cx.look();
        let steps = thinking.steps;
        let part = if steps > 1 {
            thinking.at as f32 / (steps - 1) as f32
        } else {
            0.5
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s12())
            .h(foot() - space::s6())
            .mt(space::s6())
            .px(space::s12())
            .rounded(corner())
            .bg(look.fill.quiet)
            .child(Orb::new(part))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(thinking.name.clone()),
                    )
                    .child(
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(look.ink.secondary)
                            .child(thinking.about),
                    ),
            )
            .when(steps > 1, |el| {
                el.child(
                    Slider::new("thinking", format!("Thinking: {}", thinking.name), part)
                        .stops(steps)
                        .on_change(move |to, window, cx| {
                            think((to * (steps - 1) as f32).round() as usize, window, cx)
                        }),
                )
            })
            .map(|el| {
                let _ = window;
                el
            })
    }
}

impl RenderOnce for Models {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let without = self.without.take();
        let thinking = self.thinking.take().filter(|_| without.is_none());
        let alone = without.is_some();
        let rail = self.rail(window, cx);
        let body = match without {
            Some(without) => div()
                .size_full()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .gap(space::s4())
                .child(
                    div()
                        .step(text::title())
                        .text_color(look.ink.primary)
                        .child(without.title),
                )
                .child(
                    div()
                        .max_w(size::site())
                        .text_center()
                        .step(text::body())
                        .text_color(look.ink.secondary)
                        .child(without.about),
                )
                .child(
                    div()
                        .flex()
                        .gap(space::s8())
                        .mt(space::s12())
                        .children(without.actions),
                )
                .into_any_element(),
            None => self.rows(window, cx).into_any_element(),
        };
        if alone {
            return body;
        }
        let line = self.line(cx);
        let foot =
            thinking.map(|thinking| Self::foot(thinking, self.presses.think.clone(), window, cx));
        div()
            .id("choose-model")
            .role(Role::Dialog)
            .aria_label("Who answers")
            .size_full()
            .p(pad())
            .flex()
            .gap(pad())
            .child(rail)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(line)
                    .child(body)
                    .children(foot),
            )
            .into_any_element()
    }
}

/// A round of dots that grow and turn a little further with every step of
/// thinking. It rests once it is there.
#[derive(IntoElement)]
struct Orb {
    part: f32,
}

impl Orb {
    const DOTS: usize = 110;
    fn new(part: f32) -> Self {
        Self { part }
    }
}

impl RenderOnce for Orb {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let spring = window.use_keyed_state("orb", cx, |_, _| {
            Spring::at(self.part * 100., motion::trail() * 2)
        });
        let now = cx.background_executor().now();
        let (part, moving) = spring.update(cx, |spring, _| {
            spring.aim(self.part * 100., motion::trail() * 2, look.reduce_motion);
            let moving = spring.step(now);
            (spring.value() / 100., moving)
        });
        if moving {
            window.request_animation_frame();
        }
        let ink = look.ink.primary;
        canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, _, window, _| {
                let middle = bounds.center();
                let round = bounds.size.width / 2.;
                let golden = std::f32::consts::PI * (3. - 5_f32.sqrt());
                let turned = part * std::f32::consts::PI * 1.4;
                let lean = 0.42_f32;
                for i in 0..Self::DOTS {
                    let y = 1. - (i as f32 + 0.5) / Self::DOTS as f32 * 2.;
                    let ring = (1. - y * y).sqrt();
                    let angle = golden * i as f32 + turned;
                    let (x, z) = (angle.cos() * ring, angle.sin() * ring);
                    // It leans towards the eye.
                    let (y, z) = (
                        y * lean.cos() - z * lean.sin(),
                        y * lean.sin() + z * lean.cos(),
                    );
                    let near = (z + 1.) / 2.;
                    // More of it wakes with every step, from the front.
                    let awake = ((part * 1.25 + 0.28) - (1. - near) * 0.9).clamp(0.12, 1.);
                    let side = gpui::px((0.7 + near * 1.05) * (0.8 + awake * 0.45));
                    let at = point(
                        middle.x + round * x * 0.94 - side / 2.,
                        middle.y - round * y * 0.94 - side / 2.,
                    );
                    window.paint_quad(
                        fill(
                            Bounds::new(at, area(side, side)),
                            ink.opacity((0.16 + near * 0.84) * awake),
                        )
                        .corner_radii(side / 2.),
                    );
                }
            },
        )
        .flex_none()
        .size(size::thinking())
    }
}

/// What the field says about who answers: the mark, the model and how hard it
/// thinks. It opens the choice.
#[derive(IntoElement)]
pub struct ModelButton {
    maker: Maker,
    name: SharedString,
    thinking: Option<SharedString>,
    open: bool,
    press: Option<Handler>,
}

impl ModelButton {
    pub fn new(maker: Maker, name: impl Into<SharedString>) -> Self {
        Self {
            maker,
            name: name.into(),
            thinking: None,
            open: false,
            press: None,
        }
    }
    pub fn thinking(mut self, thinking: Option<SharedString>) -> Self {
        self.thinking = thinking;
        self
    }
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for ModelButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&"choose-model-button".into(), Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let round = size::control_m() / 2.;
        let tone = if self.open {
            look.fill.quiet_on
        } else {
            warm.tone(
                gpui::transparent_black(),
                look.fill.quiet_hover,
                look.fill.quiet_pressed,
            )
        };
        let level = look.edge(Relief::Level, Reach::Control);
        let el = div()
            .id("choose-model-button")
            .role(Role::Button)
            .aria_label(format!("Who answers: {}", self.name))
            .aria_expanded(self.open)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s6())
            .h(size::control_m())
            .pl(space::s8())
            .pr(space::s12())
            .rounded(round)
            .bg(tone)
            .when(self.open, |el| el.lit(round, level))
            .whitespace_nowrap()
            .child(MakerMark::new(self.maker).size(space::s16()))
            .child(
                div()
                    .step(text::label())
                    .text_color(look.ink.primary)
                    .child(self.name),
            )
            .when_some(self.thinking, |el, thinking| {
                el.child(
                    div()
                        .step(text::body())
                        .text_color(look.ink.tertiary)
                        .child(thinking),
                )
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(round, &look))
            });
        // It opens on the way down, as every menu does.
        match self.press {
            Some(press) => touch.opens(
                el,
                Default::default(),
                Rc::new(move |_, window, cx| press(window, cx)),
            ),
            None => touch.wire(el, None),
        }
    }
}
