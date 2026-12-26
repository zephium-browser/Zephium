//! How far a thing to do has come, and how much it matters.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, point, px, size as area, Animation, AnimationExt as _, App, Bounds,
    ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Toggled, Window,
};

use super::{Handler, Held, Pointer, Touch};
use crate::material::{focus_ring, Edge, Outline};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, motion, size, space, ActiveLook as _, Look, Near};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stand {
    #[default]
    Todo,
    Doing,
    Waiting,
    Done,
    /// Given up on.
    Dropped,
    /// It waits for a word from the person.
    Asks,
}

impl Stand {
    pub fn closed(self) -> bool {
        matches!(self, Self::Done | Self::Dropped)
    }
}

/// The round mark before a task.
#[derive(IntoElement)]
pub struct StandMark {
    stand: Stand,
    size: Pixels,
    /// It would be done with one press.
    offers: bool,
    /// It has just come to this.
    fresh: Option<ElementId>,
}

impl StandMark {
    pub fn new(stand: Stand) -> Self {
        Self {
            stand,
            size: size::mark(),
            offers: false,
            fresh: None,
        }
    }
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
    fn offers(mut self, offers: bool) -> Self {
        self.offers = offers;
        self
    }
    fn fresh(mut self, id: Option<ElementId>) -> Self {
        self.fresh = id;
        self
    }
}

fn middle(of: Bounds<Pixels>, wide: Pixels, high: Pixels) -> Bounds<Pixels> {
    Bounds::new(of.center() - point(wide / 2., high / 2.), area(wide, high))
}

/// The ring and what is in it. `way` is how much of it is there.
fn paint(stand: Stand, way: f32, bounds: Bounds<Pixels>, look: &Look, window: &mut Window) {
    let side = bounds.size.width;
    let ring = |ink: Hsla, window: &mut Window| {
        Outline::rounded(bounds, side / 2.).paint(&Edge::closed(ink, line::mark()), window)
    };
    let dot = |part: f32, ink: Hsla, window: &mut Window| {
        let dot = middle(bounds, side * part, side * part);
        window.paint_quad(fill(dot, ink).corner_radii(dot.size.width / 2.))
    };
    match stand {
        Stand::Todo => ring(look.ink.tertiary, window),
        // Half of it is there.
        Stand::Doing => {
            ring(look.ink.secondary, window);
            let round = side * 0.29 * way;
            let half = Bounds::new(
                bounds.center() - point(round, round),
                area(round, round * 2.),
            );
            let half = fill(half, look.ink.secondary);
            window.paint_quad(half.corner_radii(gpui::Corners {
                top_left: round,
                bottom_left: round,
                ..Default::default()
            }));
        }
        Stand::Waiting => {
            ring(look.ink.tertiary, window);
            for off in [-1., 1.] {
                let mut bar = middle(bounds, side * 0.1, side * 0.36);
                bar.origin.x += side * 0.11 * off;
                window.paint_quad(fill(bar, look.ink.secondary).corner_radii(bar.size.width / 2.));
            }
        }
        Stand::Done => {
            if way < 1. {
                ring(look.ink.tertiary, window);
            }
            dot(way, look.ink.tertiary, window)
        }
        Stand::Dropped => {
            ring(look.ink.faint, window);
            let bar = middle(bounds, side * 0.42 * way, side * 0.1);
            window.paint_quad(fill(bar, look.ink.tertiary).corner_radii(bar.size.height / 2.));
        }
        Stand::Asks => ring(look.status.wait.solid, window),
    }
}

impl RenderOnce for StandMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (stand, side) = (self.stand, self.size);
        let ring = move |way: f32| {
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| paint(stand, way, bounds, &look, window),
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        let look = cx.look();
        let tick = match stand {
            Stand::Done => Some(look.tone.well),
            Stand::Todo | Stand::Doing | Stand::Waiting | Stand::Asks if self.offers => {
                Some(look.ink.secondary)
            }
            _ => None,
        };
        let plain = !(self.offers && matches!(stand, Stand::Doing | Stand::Waiting));
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(side)
            .child(match self.fresh {
                Some(id) => div()
                    .absolute()
                    .size_full()
                    .with_animation(id, Animation::new(motion::menu_seen()), {
                        move |el, t| el.child(ring(1. - (1. - t).powi(3)))
                    })
                    .into_any_element(),
                // A press on what is under way finishes it: the ring stays
                // and its middle gives way to the tick.
                None if !plain => {
                    let ink = look.ink.tertiary;
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            Outline::rounded(bounds, side / 2.)
                                .paint(&Edge::closed(ink, line::mark()), window)
                        },
                    )
                    .absolute()
                    .size_full()
                    .into_any_element()
                }
                None => ring(1.).into_any_element(),
            })
            .when_some(tick, |el, ink| {
                el.child(Glyph::new(Sign::Tick).size(side * 0.72).color(ink))
            })
    }
}

/// The mark as something to press.
#[derive(IntoElement)]
pub struct StandButton {
    id: ElementId,
    name: SharedString,
    stand: Stand,
    fresh: bool,
    near: Near,
    press: Option<Handler>,
}

impl StandButton {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, stand: Stand) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            stand,
            fresh: false,
            near: Near::HERE,
            press: None,
        }
    }
    /// It came to this just now, and shows it.
    pub fn fresh(mut self, fresh: bool) -> Self {
        self.fresh = fresh;
        self
    }
    /// On something that is not drawn at its own size.
    pub fn near(mut self, near: Near) -> Self {
        self.near = near;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for StandButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let over = touch.pointer(cx) != Pointer::Away && !self.stand.closed();
        let fresh = self.fresh && !cx.look().reduce_motion;
        let side = self.near.of(size::mark());
        // More to press than what is seen.
        let room = self.near.of(size::control_s());
        let pad = (room - side) / 2.;
        let el = div()
            .id(self.id.clone())
            .role(Role::CheckBox)
            .aria_label(self.name)
            .aria_toggled(if self.stand.closed() {
                Toggled::True
            } else {
                Toggled::False
            })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(room)
            .m(-pad)
            .cursor_pointer()
            .child(
                StandMark::new(self.stand)
                    .size(side)
                    .offers(over)
                    .fresh(fresh.then(|| (self.id, "turn").into())),
            )
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(room / 2., &cx.look()))
            });
        touch.wire(el, self.press)
    }
}

/// How much it matters, as bars that rise. The highest is red.
#[derive(IntoElement)]
pub struct Weight {
    level: u8,
    quiet: bool,
}

impl Weight {
    pub const MOST: u8 = 4;

    pub fn new(level: u8) -> Self {
        Self {
            level,
            quiet: false,
        }
    }
    /// Something beside it is red already.
    pub fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }
}

impl RenderOnce for Weight {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let level = self.level.min(Self::MOST);
        let on = if level == Self::MOST && !self.quiet {
            look.status.bad.solid
        } else {
            look.ink.secondary
        };
        let off = look.ink.faint;
        let (wide, high) = (space::s12(), space::s12() - space::s2());
        div().flex_none().w(wide).h(high).child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let bar = wide / 4.;
                    let step = (wide - bar) / 2.;
                    for n in 0..3u8 {
                        let tall = high * [0.45, 0.72, 1.][usize::from(n)];
                        let at = Bounds::new(
                            point(bounds.left() + step * f32::from(n), bounds.bottom() - tall),
                            area(bar, tall),
                        );
                        let ink = if n < level { on } else { off };
                        window.paint_quad(fill(at, ink).corner_radii(px(1.)));
                    }
                },
            )
            .size_full(),
        )
    }
}
