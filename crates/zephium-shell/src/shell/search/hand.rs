//! What can be done with a thing by pointing at it: press, look, keep, choose
//! to compare, and carry out onto the canvas.

use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AppContext as _, Div, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Render, Role, Stateful, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_ui::parts::card::{piece, Hold};
use zephium_ui::parts::found::{say, Pane, Scale, Still};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook};

/// Something carried off the map.
pub(super) struct Carried {
    spot: Spot,
    id: u64,
}

impl Carried {
    pub fn spot(&self) -> Spot {
        self.spot
    }
    /// Whether it is of the search in front.
    pub fn is_from(&self, layer: &SearchLayer) -> bool {
        layer.laid.spots.contains(&(self.spot, self.id))
    }
}

/// How it looks in the hand: as its picture, or by its name.
struct InHand {
    name: SharedString,
    /// With its width over its height.
    picture: Option<(Still, f32)>,
}

/// The room a price takes at the end of a row.
const PRICE: f32 = 76.;
/// The longer side of a picture in the hand.
const HELD: f32 = 168.;

impl Render for InHand {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let lift = Hold {
            lift: 1.,
            ..Hold::default()
        };
        let held = piece(lift, &look);
        let one = Scale(1.);
        if let Some((still, ratio)) = &self.picture {
            return held.p(space::s4()).child(
                div()
                    .w(px(HELD * ratio.min(1.)))
                    .h(px(HELD / ratio.max(1.)))
                    .child(Pane {
                        still: still.clone(),
                        corner: radius::inner(radius::card(), space::s4()),
                        scale: one,
                    }),
            );
        }
        held.px(space::s12())
            .py(space::s8())
            .max_w(size::sidebar())
            .child(say(
                self.name.clone(),
                text::label(),
                1,
                look.ink.primary,
                one,
            ))
    }
}

impl SearchLayer {
    /// It leads to a page, so it can be kept. Other names are searched for.
    pub(super) fn has_page(&self, spot: Spot) -> bool {
        match spot {
            Spot::Cell(arm, i) => self.entry(arm, i).is_some_and(|e| e.url.is_some()),
            _ => false,
        }
    }

    pub(super) fn can_compare(&self, spot: Spot) -> bool {
        match spot {
            Spot::Cell(arm, _) => {
                let topic = self.laid.arms.get(arm).map(|a| a.topic);
                !matches!(topic, None | Some(Topic::Leaders | Topic::Pictures))
            }
            _ => false,
        }
    }

    #[cfg(feature = "check-app")]
    pub fn check_target(&self, more: bool, cx: &gpui::App) -> Option<Point> {
        let canvas = self.canvas.read(cx);
        let view = canvas.viewport();
        self.spots().find_map(|spot|{
            if if more { !matches!(spot,Spot::More(_)) }
                else { !matches!(spot,Spot::Cell(a,_) if self.laid.arms[a].topic==Topic::Views && self.has_page(spot)) }
            {return None;}
            let point=canvas.camera().screen(self.world(self.rect(spot)?).center(),view);
            view.expand(Point::new(-40.,-80.)).overlaps(Rect::between(point,point)).then_some(point)
        })
    }

    /// Where the first picture in view is in the window.
    #[cfg(feature = "check-app")]
    pub fn a_picture(&self, cx: &gpui::App) -> Option<(Point, String)> {
        let canvas = self.canvas.read(cx);
        let (camera, view) = (canvas.camera(), canvas.viewport());
        self.spots().find_map(|spot| {
            self.carried_picture(spot)?;
            let at = camera.screen(self.world(self.rect(spot)?).center(), view);
            let inside = view
                .expand(Point::new(-60., -90.))
                .overlaps(Rect::new(at.x, at.y, 1., 1.));
            let Spot::Cell(arm, i) = spot else {
                return None;
            };
            inside.then_some((at, self.entry(arm, i)?.url.as_ref()?.to_string()))
        })
    }

    fn carried_picture(&self, spot: Spot) -> Option<(Still, f32)> {
        let Spot::Cell(arm, i) = spot else {
            return None;
        };
        if self.laid.arms.get(arm)?.topic != Topic::Pictures {
            return None;
        }
        let still = self.seen_still(self.entry_seen(self.entry(arm, i)?));
        let Still::Ready { image, .. } = &still else {
            return None;
        };
        let ratio = crate::media::aspect(image).clamp(0.4, 2.5);
        Some((still, ratio))
    }

    /// Everything that can be done with a thing by pointing at it.
    pub(super) fn wire(
        &self,
        el: Div,
        spot: Spot,
        id: u64,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let title: SharedString = name.to_owned().into();
        let carried = Carried { spot, id };
        let picture = self.carried_picture(spot);
        el.id(("found", id))
            .role(match spot {
                Spot::More(_) | Spot::Past(_) => Role::Button,
                _ => Role::Link,
            })
            .aria_label(title.clone())
            .cursor_pointer()
            // The canvas under it would start to choose cards with the same
            // press. Moving the view over it still works.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.canvas.read(cx).moves_by_hand() {
                        this.pin();
                        this.focus.focus(window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }),
            )
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                let next = inside.then_some(spot);
                if this.over != next && (*inside || this.over == Some(spot)) {
                    this.over = next;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                if !this.laid.spots.contains(&(spot, id)) {
                    return;
                }
                let keys = e.modifiers();
                if keys.shift || keys.secondary(cx) {
                    this.mark(spot, cx);
                } else {
                    this.activate(spot, e.click_count() >= 2, cx);
                }
            }))
            .when(
                matches!(spot, Spot::Subject | Spot::Part(_)) || self.has_page(spot),
                |el| {
                    el.on_drag(carried, move |_, _, _, cx| {
                        cx.new(|_| InHand {
                            name: title.clone(),
                            picture: picture.clone(),
                        })
                    })
                },
            )
    }

    /// Keeps and marks what the pointer is on, for a hand on the mouse.
    pub(super) fn actions(&self, spot: Spot, id: u64, scale: Scale, cx: &mut Context<Self>) -> Div {
        let button = |id, sign, name: &'static str, keys: &'static str| {
            Button::icon(id, sign, name)
                .kind(ButtonKind::Usual)
                .size(ButtonSize::Small)
                .help_keys(keys)
        };
        let act = |act: fn(&mut Self, Spot, &mut Context<Self>)| {
            let weak = cx.weak_entity();
            move |window: &mut Window, cx: &mut gpui::App| {
                // What lies under the button keeps its own press.
                cx.stop_propagation();
                let _ = weak.update(cx, |this, cx| {
                    if this.laid.spots.contains(&(spot, id)) {
                        this.focus.focus(window, cx);
                        act(this, spot, cx)
                    }
                });
            }
        };
        let topic = match spot {
            Spot::Cell(arm, _) => self.laid.arms.get(arm).map(|a| a.topic),
            _ => None,
        };
        // What something costs stays in sight.
        let right = match topic {
            Some(Topic::Picks | Topic::Shops) => px(PRICE * scale.0),
            _ => space::s4(),
        };
        div()
            .absolute()
            .top(space::s4())
            .right(right)
            .flex()
            .gap(space::s4())
            .when(spot == Spot::Subject || self.has_page(spot), |el| {
                el.child(
                    button(
                        "expand",
                        Sign::Whole,
                        "Open full size",
                        "Double-click or Enter",
                    )
                    .on_press(act(|this, spot, cx| this.activate(spot, true, cx))),
                )
                .child(
                    button("look-at", Sign::Open, "Look without opening", "Space")
                        .on_press(act(|this, spot, cx| this.peek(spot, cx))),
                )
                .child(
                    button("keep", Sign::Add, "Keep in the workspace", "K")
                        .on_press(act(|this, spot, cx| this.choose(spot, true, None, cx))),
                )
            })
            .when(self.can_compare(spot), |el| {
                el.child(
                    button("mark", Sign::Split, "Compare", "C")
                        .on_press(act(|this, spot, cx| this.mark(spot, cx))),
                )
            })
    }
}
