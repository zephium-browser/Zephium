//! What lies under the open field, in a card of its own with a gap: what the
//! words lead to, the places the person was at, or the models to choose from.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, point, relative, size as area, AnyElement, App, Bounds, Div, ElementId, FontWeight,
    HighlightStyle, InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, Pixels,
    RenderImage, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    StyledImage as _, StyledText, Window,
};

use super::Hang;
use crate::material::{edge_layer, focus_ring, Reach, Relief};
use crate::parts::card::pane_edge;
use crate::parts::slip::Ground;
use crate::parts::{covers, Changed, Handler, Held, Name, Place, Slip, Touch, Typed};
use crate::tokens::{motion, radius, size, space, text, ActiveLook, Depth};

/// Between the sheet's edge and what is in it.
pub fn pad() -> Pixels {
    space::s6()
}

/// The corners of what lies in the foot of the sheet.
pub fn corner() -> Pixels {
    radius::inner(radius::window(), pad())
}

/// Where that card lies under the field at rest in `settled`, `high` high: as
/// wide as the piece it hangs from.
pub fn place(settled: &Hang, high: Pixels) -> Bounds<Pixels> {
    let (line, from) = (settled.bounds(), settled.piece());
    // One thing alone on the piece makes it too narrow to line up with.
    let wide = size::field_piece().0.min(line.size.width);
    // Under a short line it takes the room at both sides of it.
    let most = settled.well.size.width - space::s12() * 2.;
    let wide = wide.max((size::field_least() * 1.2).min(most).max(Pixels::ZERO));
    let half = wide / 2. + space::s12();
    let (first, last) = (settled.well.left() + half, settled.well.right() - half);
    let middle = line.center().x.min(last).max(first);
    let top = from.map_or(line.bottom(), |piece| piece.bottom()) + space::s8();
    Bounds::new(point((middle - wide / 2.).round(), top), area(wide, high))
}

/// The card, `shown` of the way there. It has its place and its width from its
/// first frame.
pub fn under(
    at: Bounds<Pixels>,
    shown: f32,
    content: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let look = cx.look();
    let round = radius::window();
    div()
        .absolute()
        .left(at.left())
        .top(at.top() - motion::menu_rise() * (1. - shown))
        .w(at.size.width)
        .h(at.size.height)
        .opacity(shown)
        .occlude()
        .rounded(round)
        .bg(look.tone.overlay)
        .shadow(look.shadow(Depth::Overlay))
        .child(covers("under-field", window, cx))
        .child(
            div()
                .size_full()
                .rounded(round)
                .overflow_hidden()
                .child(content),
        )
        .child(edge_layer(round, look.edge(Relief::Raised, Reach::Panel)))
}

/// One thing the words lead to.
#[derive(IntoElement)]
pub struct Hit {
    id: ElementId,
    name: SharedString,
    /// How much of the name the person has typed already.
    typed: usize,
    detail: Option<SharedString>,
    lead: Option<AnyElement>,
    end: Option<AnyElement>,
    chosen: bool,
    over: bool,
    place: Option<(Place, u128)>,
    held: Held,
    press: Option<Handler>,
    more: Option<Handler>,
}

impl Hit {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            typed: 0,
            detail: None,
            lead: None,
            end: None,
            chosen: false,
            over: false,
            place: None,
            held: Held::default(),
            press: None,
            more: None,
        }
    }
    /// The first `bytes` of the name are the person's own words: the rest is
    /// what they would add.
    pub fn typed(mut self, bytes: usize) -> Self {
        self.typed = bytes;
        self
    }
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into()).filter(|d: &SharedString| !d.is_empty());
        self
    }
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }
    /// It is done with, and still there.
    pub fn over(mut self, over: bool) -> Self {
        self.over = over;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
    /// The other button of the pointer.
    pub fn on_more(mut self, more: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.more = Some(Rc::new(more));
        self
    }
    pub fn height() -> Pixels {
        size::control_l()
    }
}

impl RenderOnce for Hit {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let corner = corner();
        let own = self.typed.min(self.name.len());
        let own = if self.name.is_char_boundary(own) {
            own
        } else {
            0
        };
        let styled = StyledText::new(self.name.clone()).with_highlights(
            [
                (
                    0..own,
                    HighlightStyle {
                        color: Some(look.ink.secondary),
                        font_weight: Some(FontWeight(text::body().weight)),
                        ..HighlightStyle::default()
                    },
                ),
                (own..self.name.len(), HighlightStyle::default()),
            ]
            .into_iter()
            .filter(|(range, _)| !range.is_empty()),
        );
        let name = match own {
            0 => Name::new(self.name.clone()).into_any_element(),
            _ => styled.into_any_element(),
        };
        let el = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.name)
            .aria_selected(self.chosen)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(Self::height())
            .pl(space::s6())
            .pr(space::s8())
            .rounded(corner)
            .step(text::label())
            .text_color(if self.over {
                look.ink.tertiary
            } else {
                look.ink.primary
            })
            .when_some(self.place.filter(|_| self.chosen), |el, (place, row)| {
                el.child(place.here(row))
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(size::control_s())
                    .children(self.lead),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(space::s8())
                    .child(
                        div()
                            .min_w_0()
                            .when(self.detail.is_some(), |el| el.max_w(relative(0.72)))
                            .one_line()
                            .child(name),
                    )
                    .when_some(self.detail, |el, detail| {
                        el.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .one_line()
                                .step(text::body())
                                .text_color(look.ink.tertiary)
                                .child(detail),
                        )
                    }),
            )
            .children(
                self.end
                    .map(|end| div().flex().flex_none().items_center().child(end)),
            )
            .when_some(self.more, |el, more| {
                el.on_mouse_down(MouseButton::Right, move |_, window, cx| more(window, cx))
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(corner, &look))
            });
        touch.wire(el, self.press)
    }
}

/// The things found, under one slip that the keys slide and the pointer
/// carries along. Groups are told apart by room.
#[derive(IntoElement)]
pub struct Hits {
    id: ElementId,
    groups: Vec<Vec<Hit>>,
    chosen: usize,
    by_keys: bool,
    over: Option<Changed<usize>>,
}

impl Hits {
    pub fn new(
        id: impl Into<ElementId>,
        groups: Vec<Vec<Hit>>,
        chosen: usize,
        by_keys: bool,
    ) -> Self {
        Self {
            id: id.into(),
            groups,
            chosen,
            by_keys,
            over: None,
        }
    }
    pub fn on_over(mut self, over: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.over = Some(Rc::new(over));
        self
    }
    fn between() -> Pixels {
        space::s6()
    }
    /// How high groups of so many rows are.
    pub fn height(groups: &[usize]) -> Pixels {
        let rows: usize = groups.iter().sum();
        let gaps = groups.iter().filter(|n| **n > 0).count().saturating_sub(1);
        Hit::height() * rows as f32 + Self::between() * gaps as f32
    }
}

impl RenderOnce for Hits {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let place = Place::default();
        let corner = corner();
        let slip = Slip::new(self.id.clone(), &place, corner)
            .ground(Ground::Menu)
            .at_once(!self.by_keys);
        let (chosen, over) = (self.chosen, self.over);
        let mut row = 0;
        let mut first = true;
        let mut groups = Vec::new();
        for hits in self.groups.into_iter().filter(|hits| !hits.is_empty()) {
            let hits: Vec<_> = hits
                .into_iter()
                .map(|mut hit| {
                    let i = row;
                    row += 1;
                    hit.chosen = i == chosen;
                    hit.place = Some((place.clone(), i as u128));
                    let over = over.clone().filter(|_| i != chosen);
                    div()
                        .id(("hit", i))
                        .when_some(over, |el, over| {
                            el.on_mouse_move(move |_, window, cx| over(i, window, cx))
                        })
                        .child(hit)
                })
                .collect();
            groups.push(
                div()
                    .flex()
                    .flex_col()
                    .when(!first, |el| el.mt(Self::between()))
                    .children(hits),
            );
            first = false;
        }
        div()
            .id(self.id)
            .role(Role::List)
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .child(div().absolute().top_0().left_0().size_full().child(slip))
            .children(groups)
    }
}

/// A place at a glance: its picture, and what it is called.
pub struct Glance {
    pub name: SharedString,
    pub picture: Option<Arc<RenderImage>>,
    /// Its site, or what kind of thing it is.
    pub mark: AnyElement,
    /// The same, as large as it stands in a place without a picture.
    pub large: AnyElement,
}

/// Up to a handful of places beside each other.
#[derive(IntoElement)]
pub struct Glances {
    id: ElementId,
    title: SharedString,
    places: Vec<Glance>,
    /// How many have room beside each other.
    room: usize,
    /// The one the keys or the pointer are on.
    chosen: Option<usize>,
    over: Option<Changed<Option<usize>>>,
    press: Option<Changed<usize>>,
}

impl Glances {
    /// How many stand beside each other.
    pub const MANY: usize = 4;

    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        places: Vec<Glance>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            places,
            room: Self::MANY,
            chosen: None,
            over: None,
            press: None,
        }
    }
    pub fn room(mut self, many: usize) -> Self {
        self.room = many.min(Self::MANY);
        self
    }
    pub fn chosen(mut self, chosen: Option<usize>) -> Self {
        self.chosen = chosen;
        self
    }
    pub fn on_over(
        mut self,
        over: impl Fn(Option<usize>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.over = Some(Rc::new(over));
        self
    }
    pub fn on_press(mut self, press: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }

    fn head() -> Pixels {
        text::caption().line + space::s6() * 2.
    }
    fn foot() -> Pixels {
        text::small().line + space::s8() + space::s6()
    }
    pub fn height() -> Pixels {
        Self::head() + space::s4() + size::glance() + Self::foot()
    }
}

impl RenderOnce for Glances {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let corner = corner();
        let inner = radius::inner(corner, space::s4());
        let (chosen, over, press) = (self.chosen, self.over, self.press);
        let id = self.id.clone();
        let places: Vec<_> = self
            .places
            .into_iter()
            .enumerate()
            .map(|(i, place)| {
                let touch = Touch::new(
                    &(id.clone(), SharedString::from(i.to_string())).into(),
                    Held::default(),
                    window,
                    cx,
                )
                .part();
                let here = chosen == Some(i);
                let over = over.clone();
                let press = press
                    .clone()
                    .map(|press| -> Handler { Rc::new(move |window, cx| press(i, window, cx)) });
                let shown = div()
                    .relative()
                    .w_full()
                    .h(size::glance())
                    .rounded(inner)
                    .bg(look.fill.quiet)
                    .overflow_hidden()
                    .map(|el| match place.picture {
                        Some(picture) => el.child(
                            img(picture)
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .rounded(inner),
                        ),
                        None => el.flex().items_center().justify_center().child(place.large),
                    })
                    .child(edge_layer(inner, pane_edge(&look)));
                let el = div()
                    .id(("glance", i))
                    .role(Role::ListItem)
                    .aria_label(place.name.clone())
                    .aria_selected(here)
                    .relative()
                    .flex()
                    .flex_col()
                    .w_full()
                    .p(space::s4())
                    .rounded(corner)
                    .when(here, |el| el.bg(look.fill.quiet_hover))
                    .child(shown)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::s6())
                            .mt(space::s6())
                            .h(text::small().line)
                            .px(space::s2())
                            .child(place.mark)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .one_line()
                                    .step(text::small())
                                    .text_color(if here {
                                        look.ink.primary
                                    } else {
                                        look.ink.secondary
                                    })
                                    .child(Name::new(place.name)),
                            ),
                    );
                div()
                    .id(("glance-place", i))
                    .flex_1()
                    .min_w_0()
                    .when_some(over, |el, over| {
                        el.on_hover(move |inside, window, cx| over(inside.then_some(i), window, cx))
                    })
                    .child(touch.wire(el, press))
            })
            .collect();
        let empty = self.room.saturating_sub(places.len());
        div()
            .id(self.id)
            .role(Role::List)
            .aria_label(self.title.clone())
            .flex()
            .flex_col()
            .flex_none()
            .child(
                div()
                    .h(Self::head())
                    .px(space::s6())
                    .flex()
                    .items_center()
                    .step(text::caption())
                    .text_color(look.ink.tertiary)
                    .child(self.title),
            )
            .child(
                div()
                    .flex()
                    .gap(space::s2())
                    .children(places)
                    // Fewer keep the size they have when there are more.
                    .children((0..empty).map(|_| div().flex_1().min_w_0().p(space::s4()))),
            )
    }
}
