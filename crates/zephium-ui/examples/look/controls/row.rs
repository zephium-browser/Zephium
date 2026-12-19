use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement,
    Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::slip::Place;
use super::{held, Handler, Held, Pointer, RunMark, RunState, Touch, Typed, Warm};
use crate::glyph::{Glyph, Sign};
use crate::material::focus_ring;
use crate::motion::{arrival, Opening};
use crate::tokens::{opacity, radius, size, space, text, ActiveLook, Look};

/// The thin line that ties a group's rows together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    None,
    Through,
}

/// A row of the sidebar: a workspace, or a card in the outline.
#[derive(IntoElement)]
pub struct TabRow {
    id: ElementId,
    name: SharedString,
    sign: Option<Sign>,
    picture: Option<AnyElement>,
    run: Option<RunState>,
    /// A count or a time at the end.
    end: Option<SharedString>,
    chosen: bool,
    /// Where a group's arrow points; `None` for a row that holds nothing.
    open: Option<bool>,
    depth: usize,
    guide: Guide,
    strong: bool,
    actions: Vec<AnyElement>,
    /// The list slides one slip under its rows, and this is where to tell it.
    place: Option<(Place, usize)>,
    held: Held,
    press: Option<Handler>,
}

held!(TabRow);

impl TabRow {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            sign: None,
            picture: None,
            run: None,
            end: None,
            chosen: false,
            open: None,
            depth: 0,
            guide: Guide::None,
            strong: false,
            actions: Vec::new(),
            place: None,
            held: Held::default(),
            press: None,
        }
    }
    pub fn sign(mut self, sign: Sign) -> Self {
        self.sign = Some(sign);
        self
    }
    pub fn picture(mut self, picture: impl IntoElement) -> Self {
        self.picture = Some(picture.into_any_element());
        self
    }
    pub fn run(mut self, run: RunState) -> Self {
        self.run = Some(run);
        self
    }
    pub fn end(mut self, end: impl Into<SharedString>) -> Self {
        self.end = Some(end.into());
        self
    }
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }
    /// A group, open or folded.
    pub fn group(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }
    /// Lies in a group, tied to it by a thin line.
    pub fn inside(mut self, depth: usize) -> Self {
        self.depth = depth;
        self.guide = Guide::Through;
        self
    }
    /// The name at full strength while not chosen.
    pub fn strong(mut self) -> Self {
        self.strong = true;
        self
    }
    /// Small buttons that take the place of the end while the pointer is here.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn place(mut self, place: &Place, row: usize) -> Self {
        self.place = Some((place.clone(), row));
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

/// What a row lies on: nothing, a breath of tone under the pointer, or a slip.
fn ground(slip: bool, chosen: bool, warm: Warm, look: &Look) -> Hsla {
    let none = gpui::transparent_black();
    let (away, over) = match (chosen, slip) {
        (true, true) => (look.fill.slip, look.fill.slip),
        (true, false) => (none, none),
        (false, _) => (none, look.fill.quiet.opacity(0.6)),
    };
    warm.tone(away, over, look.fill.quiet_pressed)
}

impl RenderOnce for TabRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let pointer = touch.pointer(cx);
        let warm = touch.warm(window, cx);
        let here = pointer != Pointer::Away;
        let ink = &look.ink;
        let inked = |strong: bool| {
            let rest = if strong { ink.primary } else { ink.secondary };
            warm.tone(rest, ink.primary, ink.primary)
        };
        let words = inked(self.chosen || self.strong);
        let sign_ink = inked(self.chosen);
        // A slip that slides is drawn by the list.
        let slip = self.chosen && self.place.is_none();
        let tone = ground(slip, self.chosen, warm, &look);
        let indent = size::indent() * self.depth as f32;
        let guide = self.guide == Guide::Through && self.depth > 0;
        let el = div()
            .id(self.id)
            .role(Role::TreeItem)
            .aria_label(self.name.clone())
            .aria_selected(self.chosen)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(size::row())
            .pl(space::s8() + indent)
            .pr(space::s8())
            .rounded(radius::groove())
            .bg(tone)
            .step(if self.chosen {
                text::label()
            } else {
                text::body()
            })
            .text_color(words)
            .when_some(self.place.filter(|_| self.chosen), |el, (place, row)| {
                el.child(place.here(row))
            })
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .when(guide, |el| {
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(
                            space::s8()
                                + size::icon_m() / 2.
                                + size::indent() * (self.depth - 1) as f32,
                        )
                        .w(px(1.))
                        .bg(look.guide),
                )
            })
            .when_some(self.sign, |el, sign| {
                el.child(Glyph::new(sign).size(size::icon_m()).color(sign_ink))
            })
            .children(self.picture)
            .when_some(self.run, |el, run| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .w(size::icon_m())
                        .child(RunMark::new(run)),
                )
            })
            .child(div().flex_1().min_w_0().one_line().child(self.name))
            .when(here && !self.actions.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .mr(-space::s4())
                        .children(self.actions),
                )
            })
            .when_some(self.end.filter(|_| !here), |el, end| {
                el.child(
                    div()
                        .flex_none()
                        .step(text::caption())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .child(end),
                )
            })
            .when_some(self.open, |el, open| {
                el.child(
                    Glyph::new(if open { Sign::Down } else { Sign::Next })
                        .size(size::icon_s())
                        .color(look.ink.tertiary),
                )
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        touch.wire(el, self.press)
    }
}

/// Rows that fold away under the row that holds them.
#[derive(IntoElement)]
pub struct Fold {
    id: ElementId,
    open: bool,
    /// The height of everything in it.
    height: Pixels,
    rows: Vec<AnyElement>,
}

impl Fold {
    pub fn new(
        id: impl Into<ElementId>,
        open: bool,
        height: Pixels,
        rows: Vec<AnyElement>,
    ) -> Self {
        Self {
            id: id.into(),
            open,
            height,
            rows,
        }
    }
}

impl RenderOnce for Fold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = self.open;
        let reduce = cx.look().reduce_motion;
        let state = window.use_keyed_state((self.id, "fold"), cx, |_, _| {
            if open {
                Opening::fold().opened()
            } else {
                Opening::fold()
            }
        });
        let now = cx.background_executor().now();
        let (part, moving) = state.update(cx, |opening, _| {
            opening.turn(open, reduce);
            let moving = opening.step(now);
            (opening.part(), moving)
        });
        if moving {
            window.request_animation_frame();
        }
        div()
            .flex()
            .flex_col()
            .flex_none()
            .when(part < 1., |el| {
                el.h(self.height * part)
                    .overflow_hidden()
                    .opacity(arrival(part, 0.))
            })
            .when(part > 0., |el| el.children(self.rows))
    }
}

/// A row of a list: what it is, a few words about it, and what can be done.
#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    name: SharedString,
    detail: Option<SharedString>,
    lead: Option<AnyElement>,
    end: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    chosen: bool,
    /// The list slides one slip under its rows, and this is where to tell it.
    place: Option<(Place, usize)>,
    held: Held,
    press: Option<Handler>,
}

held!(ListRow);

impl ListRow {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            detail: None,
            lead: None,
            end: Vec::new(),
            actions: Vec::new(),
            chosen: false,
            place: None,
            held: Held::default(),
            press: None,
        }
    }
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    /// What stands at the end, always.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end.push(end.into_any_element());
        self
    }
    /// What can be done, while the pointer or the keyboard is here.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }
    pub fn place(mut self, place: &Place, row: usize) -> Self {
        self.place = Some((place.clone(), row));
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for ListRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let pointer = touch.pointer(cx);
        let here = pointer != Pointer::Away || self.chosen || touch.shows_focus(window);
        // A slip that slides is drawn by the list.
        let slip = self.chosen && self.place.is_none();
        let warm = touch.warm(window, cx);
        let tone = ground(slip, self.chosen, warm, &look);
        let el = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.name.clone())
            .aria_selected(self.chosen)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8() + space::s2())
            .h(size::control_l())
            .px(space::s8() + space::s2())
            .rounded(radius::groove())
            .bg(tone)
            .step(text::body())
            .text_color(look.ink.primary)
            .when_some(self.place.filter(|_| self.chosen), |el, (place, row)| {
                el.child(place.here(row))
            })
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .children(self.lead)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(space::s8())
                    .child(div().flex_none().child(self.name))
                    .when_some(self.detail, |el, detail| {
                        el.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .one_line()
                                .text_color(look.ink.tertiary)
                                .child(detail),
                        )
                    }),
            )
            .when(here && !self.actions.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(space::s2())
                        .children(self.actions),
                )
            })
            .children(self.end)
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        touch.wire(el, self.press)
    }
}
