//! Who answers: how thorough it is to be, and under that everybody who could,
//! by where they come from.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AccessibleAction, AnyElement, App, Entity, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Input, InputState};

use super::release;
use super::slip::Ground;
use super::{
    Badge, Button, ButtonKind, ButtonSize, Changed, Handler, Held, Place, Release, Slip, Tone,
    Touch, Tuner, Typed,
};
use crate::maker::{Maker, MakerMark};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook};

/// Somebody who could answer.
#[derive(Clone)]
pub struct Mind {
    pub maker: Maker,
    pub name: SharedString,
    /// What it is good for.
    pub about: Option<SharedString>,
    /// The plan it needs, when that is more than the person has.
    pub plan: Option<SharedString>,
    /// Those that are kept stand first. `None` where there is nothing to keep.
    pub kept: Option<bool>,
    pub chosen: bool,
    /// It opens a place of its own instead of answering here.
    pub leads: bool,
    /// It is nobody, and unfolds the rest of them.
    pub more: bool,
}

/// Those who come from one place.
pub struct Group {
    pub name: SharedString,
    pub minds: Vec<Mind>,
}

/// How thorough.
pub struct Deep {
    pub name: SharedString,
    pub about: SharedString,
    pub at: usize,
    /// None or one where it sets its own pace.
    pub stops: usize,
}

/// What stands in place of them while there are none.
pub struct Without {
    pub title: SharedString,
    pub about: SharedString,
    /// What can be done about it.
    pub actions: Vec<Button>,
}

/// What a press does. They are counted over all groups.
#[derive(Clone)]
pub struct Presses {
    pub pick: Changed<usize>,
    pub keep: Changed<usize>,
    pub over: Changed<usize>,
    pub deep: Changed<usize>,
    /// Where the models and keys are set up, if that is somewhere else.
    pub settings: Option<Handler>,
}

#[derive(IntoElement)]
pub struct Minds {
    /// None while nobody knows it.
    pub deep: Option<Deep>,
    pub groups: Vec<Group>,
    /// None where there are too few of them to look for one.
    pub find: Option<Entity<InputState>>,
    /// Something is typed to find one by.
    pub finding: bool,
    /// The one the keys or the pointer are on.
    pub at: usize,
    pub by_keys: bool,
    pub scroll: ScrollHandle,
    pub without: Option<Without>,
    pub presses: Presses,
}

/// So much of them is seen at once at the most.
const SEEN: f32 = 8.;

fn pad() -> Pixels {
    space::s6()
}

fn corner() -> Pixels {
    radius::inner(radius::card(), pad())
}

fn row() -> Pixels {
    size::menu_about()
}

fn title() -> Pixels {
    text::small().line + space::s8() + space::s4()
}

/// There is nothing to turn where it sets its own pace.
fn head(stops: Option<usize>) -> Pixels {
    let Some(stops) = stops else {
        return Pixels::ZERO;
    };
    let tuner = match stops > 1 {
        true => Tuner::height() + space::s4(),
        false => Pixels::ZERO,
    };
    space::s8() + text::title().line + text::small().line + tuner + space::s12()
}

impl Minds {
    /// Whatever is typed, it keeps the height of all of them.
    pub fn height(stops: Option<usize>, groups: usize, minds: usize) -> Pixels {
        let all = title() * groups as f32 + row() * minds as f32;
        pad() * 2. + head(stops) + all.min(row() * SEEN)
    }

    /// How high it is while there is nobody to choose.
    pub fn height_without() -> Pixels {
        size::site() * 0.72
    }

    fn head(&self, known: &Deep, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let settings = self.presses.settings.clone();
        let deep = self.presses.deep.clone();
        let words = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .one_line()
                    .step(text::title())
                    .text_color(look.ink.primary)
                    .child(known.name.clone()),
            )
            .child(
                div()
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.secondary)
                    .child(known.about.clone()),
            );
        // What is typed stands where it says how thorough, and nowhere else
        // before there is any of it.
        let find = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(space::s8())
            .h(text::title().line + text::small().line)
            .child(
                Glyph::new(Sign::Search)
                    .size(size::icon_s())
                    .color(look.ink.tertiary),
            )
            .children(self.typed());
        let line = div()
            .relative()
            .flex()
            .items_start()
            .gap(space::s8())
            .map(|el| match self.finding {
                true => el.child(find),
                false => el.child(words).child(
                    div()
                        .absolute()
                        .size_0()
                        .overflow_hidden()
                        .children(self.typed()),
                ),
            })
            .children(settings.map(|settings| {
                Button::icon("model-settings", Sign::Settings, "Models and keys")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(move |window, cx| settings(window, cx))
            }));
        let tuner = (known.stops > 1).then(|| {
            Tuner::new(
                "deep",
                format!("How thorough: {}", known.name),
                known.at,
                known.stops,
            )
            .on_change(move |at, window, cx| deep(at, window, cx))
            .into_any_element()
        });
        div()
            .flex_none()
            .h(head(Some(known.stops)))
            .px(space::s8())
            .pt(space::s8())
            .child(line)
            .children(tuner.map(|tuner| div().h(Tuner::height()).mt(space::s4()).child(tuner)))
    }

    fn typed(&self) -> Option<impl IntoElement> {
        let find = Input::new(self.find.as_ref()?)
            .appearance(false)
            .px_0()
            .py_0()
            .h(text::body().line)
            .text_size(text::body().size)
            .line_height(text::body().line)
            .aria_label("Find a model");
        Some(find)
    }

    fn mind(
        &self,
        i: usize,
        mind: &Mind,
        (place, armed): (&Place, &Rc<Cell<Release>>),
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let touch = Touch::new(&("mind", i).into(), Held::default(), window, cx).part();
        let here = i == self.at;
        let (pick, over) = (self.presses.pick.clone(), self.presses.over.clone());
        let keep = self.presses.keep.clone();
        let needs = mind.plan.is_some();
        let star = mind.kept.filter(|kept| here || *kept).map(|kept| {
            let (sign, name) = match kept {
                true => (Sign::StarFull, "Remove from favourites"),
                false => (Sign::Star, "Add to favourites"),
            };
            Button::icon(("keep-mind", i), sign, name)
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on_press(move |window, cx| keep(i, window, cx))
        });
        let end = match (mind.chosen, mind.leads, mind.more) {
            (true, ..) => Some((Sign::Tick, look.ink.primary)),
            (_, true, _) => Some((Sign::Next, look.ink.tertiary)),
            (.., true) => Some((Sign::Down, look.ink.tertiary)),
            _ => None,
        };
        let mark = match mind.more {
            true => div().size(size::icon_l()).into_any_element(),
            false => MakerMark::new(mind.maker)
                .size(size::icon_l())
                .into_any_element(),
        };
        let quiet = needs || mind.more;
        let el = div()
            .id(("mind", i))
            .role(Role::ListItem)
            .aria_label(match &mind.about {
                Some(about) => format!("{}. {about}", mind.name),
                None => mind.name.to_string(),
            })
            .aria_selected(mind.chosen)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s12())
            .h(row())
            .pl(space::s8())
            .pr(space::s6())
            .rounded(corner())
            .when(here, |el| el.child(place.here(i as u128)))
            .when(!here, |el| {
                el.on_mouse_move(move |_, window, cx| over(i, window, cx))
            })
            .child(div().when(needs, |el| el.opacity(0.6)).child(mark))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(match quiet {
                                true => look.ink.secondary,
                                false => look.ink.primary,
                            })
                            .child(mind.name.clone()),
                    )
                    .children(mind.about.clone().map(|about| {
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(look.ink.secondary)
                            .child(about)
                    })),
            )
            // Keeping one is not choosing it.
            .children(star.map(|star| {
                div()
                    .flex_none()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(star)
            }))
            .children(mind.plan.clone().map(|plan| Badge::new(plan, Tone::Plain)))
            .children(end.map(|(sign, ink)| {
                div()
                    .flex_none()
                    .child(Glyph::new(sign).size(size::icon_s()).color(ink))
            }));
        let take: Handler = Rc::new(move |window, cx| pick(i, window, cx));
        let said = take.clone();
        release::line(touch.wire(el, None), armed, take)
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                said(window, cx)
            })
            .into_any_element()
    }

    fn all(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let place = Place::default();
        // The press that opened it may let go over one of them.
        let armed = window
            .use_keyed_state("minds-release", cx, |window, _| {
                Rc::new(Cell::new(Release::out_at(window.mouse_position())))
            })
            .read(cx)
            .clone();
        let mut i = 0;
        let mut rows = vec![];
        for group in &self.groups {
            if group.minds.is_empty() {
                continue;
            }
            rows.push(
                div()
                    .flex_none()
                    .h(title())
                    .px(space::s8())
                    .pt(space::s8())
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child(group.name.clone())
                    .into_any_element(),
            );
            for mind in &group.minds {
                rows.push(self.mind(i, mind, (&place, &armed), window, cx));
                i += 1;
            }
        }
        if rows.is_empty() {
            return div()
                .px(space::s8())
                .py(space::s12())
                .step(text::body())
                .text_color(look.ink.tertiary)
                .child("No model has that name.")
                .into_any_element();
        }
        div()
            .id("minds")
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
                            Slip::new("minds-slip", &place, corner())
                                .ground(Ground::Menu)
                                .at_once(!self.by_keys),
                        ),
                    )
                    .children(rows),
            )
            .into_any_element()
    }
}

impl RenderOnce for Minds {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        if let Some(without) = self.without.take() {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(space::s4())
                .px(space::s16())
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
                .into_any_element();
        }
        div()
            .id("choose-model")
            .role(Role::Dialog)
            .aria_label("Who answers")
            .size_full()
            .p(pad())
            .flex()
            .flex_col()
            .children(self.deep.as_ref().map(|deep| self.head(deep, cx)))
            .child(self.all(window, cx))
            .into_any_element()
    }
}
