//! The line of tools at the left edge of the window, and the card beside it
//! that the chosen one opens. Its owner says where they stand and this draws
//! them.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, AnyElement, App, Bounds, ContentMask, Corners, ElementId, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::{held, Avatar, Button, Handler, Held, Place, Pointer, Tooltip, Touch, Typed};
use crate::material::{focus_ring, mix, Outline, Reach, Relief};
use crate::movement::between;
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth};

/// How far a tool's own ground stands in from the window's edge.
pub fn inset() -> Pixels {
    ((size::tools() - size::tool()) / 2.).round()
}

/// One tool of the line.
#[derive(IntoElement)]
pub struct ToolButton {
    id: ElementId,
    name: SharedString,
    sign: Sign,
    keys: Option<SharedString>,
    chosen: bool,
    waits: bool,
    news: bool,
    open: bool,
    place: Option<(Place, u128)>,
    avatar: Option<Avatar>,
    held: Held,
    press: Option<Handler>,
}

held!(ToolButton);

impl ToolButton {
    pub fn new(name: impl Into<SharedString>, sign: Sign) -> Self {
        let name = name.into();
        Self {
            id: ElementId::Name(name.clone()),
            name,
            sign,
            keys: None,
            chosen: false,
            waits: false,
            news: false,
            open: false,
            place: None,
            avatar: None,
            held: Held::default(),
            press: None,
        }
    }
    /// The person's own picture, in place of a mark.
    pub fn person(name: impl Into<SharedString>, avatar: Avatar) -> Self {
        let mut person = Self::new(name, Sign::Person);
        person.avatar = Some(avatar.size(size::control_m()));
        person
    }
    pub fn keys(mut self, keys: Option<SharedString>) -> Self {
        self.keys = keys;
        self
    }
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }
    /// Something in it waits for the person.
    pub fn waits(mut self, waits: bool) -> Self {
        self.waits = waits;
        self
    }
    /// Something happened in it that nobody has to answer.
    pub fn news(mut self, news: bool) -> Self {
        self.news = news;
        self
    }
    /// What comes out of it is out.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    /// Where the slip of the line lies while this one is chosen.
    pub fn place(mut self, place: &Place, row: u128) -> Self {
        self.place = Some((place.clone(), row));
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for ToolButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held {
            pointer: self.held.pointer.or(self.open.then_some(Pointer::Over)),
            ..self.held
        };
        let touch = Touch::new(&self.id, held, window, cx);
        let warm = touch.warm(window, cx);
        let chosen = self.chosen;
        let ink = if chosen || self.open {
            look.ink.primary
        } else {
            warm.tone(look.ink.secondary, look.ink.primary, look.ink.primary)
        };
        let label = if self.waits {
            SharedString::from(format!("{}, something waits for you", self.name))
        } else if self.news {
            SharedString::from(format!("{}, something new", self.name))
        } else {
            self.name.clone()
        };
        let (name, keys) = (self.name, self.keys);
        // The plate of the line lies under the chosen one.
        let ground = warm.tone(
            gpui::transparent_black(),
            if chosen {
                gpui::transparent_black()
            } else {
                look.fill.quiet
            },
            look.fill.quiet_pressed,
        );
        let at = Rc::new(Cell::new(Bounds::default()));
        let el = div()
            .on_children_prepainted({
                let at = at.clone();
                move |plate, _, _| at.set(plate.first().copied().unwrap_or_default())
            })
            .id(self.id)
            .role(Role::Tab)
            .aria_label(label)
            .aria_selected(chosen)
            .relative()
            .flex_none()
            .w(size::tools())
            .h(size::tool_step())
            .when(!chosen && !self.open, |el| {
                el.tooltip(move |window, cx| {
                    let tip = Tooltip::new(name.clone()).beside(at.get(), window);
                    match &keys {
                        Some(keys) => tip.keys(keys.clone()),
                        None => tip,
                    }
                    .view(cx)
                })
            })
            .child(
                div()
                    .absolute()
                    .left(inset())
                    .top_0()
                    .size(size::tool())
                    .rounded(radius::card())
                    .bg(ground)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(self.place.filter(|_| chosen), |el, (place, row)| {
                        el.child(place.here(row))
                    })
                    .map(|el| match self.avatar {
                        Some(avatar) => el.child(avatar),
                        None => el.child(Glyph::new(self.sign).size(size::tool_icon()).color(ink)),
                    })
                    .when(self.waits || self.news, |el| {
                        let dot = size::waits();
                        el.child(
                            div()
                                .absolute()
                                .top(space::s8() - px(1.))
                                .right(space::s6())
                                .size(dot)
                                .rounded(dot / 2.)
                                .bg(if self.waits {
                                    look.status.wait.solid
                                } else {
                                    look.ink.tertiary
                                }),
                        )
                    })
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(radius::card(), &look))
                    }),
            );
        touch.wire(el, self.press)
    }
}

/// Draws the card: on the window's material while it is `kept` beside the
/// page (1), and over the page while it only came out (0). `page` is where
/// the page begins.
pub fn ground(card: Bounds<Pixels>, kept: f32, page: Pixels) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let look = cx.look();
            let round = radius::well().min(card.size.width / 2.);
            let paint = |tone: Hsla, window: &mut Window| {
                window.paint_quad(gpui::fill(card, tone).corner_radii(round));
            };
            let veil = look.fill.card;
            if kept >= 1. {
                paint(veil, window);
            } else {
                let over = mix(
                    look.tone.overlay,
                    look.tone.material.blend(veil),
                    between(kept, 0., 0.8),
                );
                let beside = mix(over, veil, between(kept, 0.5, 1.));
                let split = page.clamp(card.left(), card.right());
                let part = |from: Pixels, to: Pixels| {
                    Some(ContentMask {
                        bounds: Bounds::from_corners(
                            point(from, bounds.top()),
                            point(to, bounds.bottom()),
                        ),
                    })
                };
                window.with_content_mask(part(card.left(), bounds.right()), |window| {
                    let mut shadow = look.shadow(Depth::Overlay);
                    for s in &mut shadow {
                        s.color = s.color.opacity(1. - kept);
                    }
                    window.paint_drop_shadows(card, Corners::all(round), &shadow);
                });
                if over == beside {
                    paint(over, window);
                } else {
                    window.with_content_mask(part(bounds.left(), split), |window| {
                        paint(beside, window);
                    });
                    window.with_content_mask(part(split, bounds.right()), |window| {
                        paint(over, window);
                    });
                }
            }
            Outline::rounded(card, round).paint(&look.edge(Relief::Raised, Reach::Panel), window);
        },
    )
    .absolute()
    .inset_0()
}

/// The first line of a card: what it is, what can be added, and the way to
/// the whole of it.
#[derive(IntoElement)]
pub struct CardHead {
    name: SharedString,
    actions: Vec<AnyElement>,
    whole: Option<Handler>,
}

impl CardHead {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            actions: Vec::new(),
            whole: None,
        }
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    /// Opens it whole, in the middle of the window.
    pub fn whole(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.whole = Some(Rc::new(press));
        self
    }
    /// The room every card's first line takes.
    pub fn height() -> Pixels {
        size::control_l()
    }
}

impl RenderOnce for CardHead {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(Self::height())
            .pl(space::s8())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .step(text::title())
                    .text_color(look.ink.primary)
                    .child(self.name),
            )
            .children(self.actions)
            .when_some(self.whole, |el, press| {
                el.child(
                    Button::icon("card-whole", Sign::Open, "Open whole")
                        .on_press(move |window, cx| press(window, cx)),
                )
            })
    }
}

/// Someone at work, or something that waits: who, what, and where it stands.
#[derive(IntoElement)]
pub struct DoingRow {
    id: ElementId,
    name: SharedString,
    detail: SharedString,
    lead: AnyElement,
    end: Option<AnyElement>,
    press: Option<Handler>,
}

impl DoingRow {
    pub fn new(
        id: impl Into<ElementId>,
        lead: impl IntoElement,
        name: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            detail: detail.into(),
            lead: lead.into_any_element(),
            end: None,
            press: None,
        }
    }
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }
    /// It waits for the person.
    pub fn waits(self, look: &crate::tokens::Look) -> Self {
        let dot = size::waits();
        self.end(div().size(dot).rounded(dot / 2.).bg(look.status.wait.solid))
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
    pub fn height() -> Pixels {
        text::label().line + text::small().line + space::s8()
    }
}

impl RenderOnce for DoingRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let tone = warm.tone(
            gpui::transparent_black(),
            look.fill.quiet.opacity(0.42),
            look.fill.quiet_pressed,
        );
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(format!("{}. {}", self.name, self.detail))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(Self::height())
            .px(space::s8())
            .rounded(radius::groove())
            .bg(tone)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(size::icon_m())
                    .child(self.lead),
            )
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
                            .child(self.name),
                    )
                    .child(
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(look.ink.secondary)
                            .child(self.detail),
                    ),
            )
            .when_some(self.end, |el, end| {
                el.child(
                    div()
                        .flex_none()
                        .step(text::caption())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .child(end),
                )
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        touch.wire(el, self.press)
    }
}
