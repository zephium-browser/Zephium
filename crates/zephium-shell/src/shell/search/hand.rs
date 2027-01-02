//! What can be done with a thing by pointing at it: press it, keep it, and
//! carry it out onto the canvas.

use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AppContext as _, Div, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Render, Role, Stateful, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_ui::parts::card::{piece, Hold};
use zephium_ui::parts::found::{say, ClipCard, Order, Pane, Scale, Still};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook};

/// Something carried out of a search.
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
        layer.is_there(self.spot, self.id)
    }
}

/// How it looks in the hand: as its picture, or by its name.
struct InHand {
    name: SharedString,
    /// With its width over its height.
    picture: Option<(Still, f32)>,
}

/// The longer side of a picture in the hand.
const HELD: f32 = 168.;
/// A part this wide has room for all its buttons.
const ALL_ACTS: f32 = 148.;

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
            .max_w(size::card())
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
    /// It leads to a page, so it can be kept.
    pub(super) fn has_page(&self, spot: Spot) -> bool {
        self.thing(spot).is_some()
    }

    /// Its address is known, so it can be kept or carried out as it lies here.
    /// A coded one is only followed when the person opens it.
    pub(super) fn is_loose(&self, spot: Spot) -> bool {
        let thing = self.thing(spot);
        thing.is_some_and(|(_, url, ..)| !zephium_search::is_result_redirect(url))
    }

    /// Where the first picture in view is in the window.
    #[cfg(feature = "check-app")]
    pub fn a_picture(&self, cx: &gpui::App) -> Option<(Point, String)> {
        let canvas = self.canvas.read(cx);
        let (camera, view) = (canvas.camera(), canvas.viewport());
        self.laid.spots.iter().find_map(|(spot, _, rect)| {
            self.carried_picture(*spot)?;
            let at = camera.screen(self.world(*rect).center(), view);
            let inside = view
                .expand(Point::new(-60., -90.))
                .overlaps(Rect::new(at.x, at.y, 1., 1.));
            inside.then(|| Some((at, self.thing(*spot)?.1.to_string())))?
        })
    }

    /// The picture it is known by, and where that lies.
    fn lead_spot(&self) -> Option<(Spot, Rect)> {
        let spots = self.laid.spots.iter();
        let large = spots.clone().find(|(spot, ..)| matches!(spot, Spot::Own));
        let large = large.filter(|_| self.large_picture().is_some());
        let mut shown = spots.filter(|(spot, ..)| self.carried_picture(*spot).is_some());
        let first = large.or_else(|| shown.next());
        first.map(|(spot, _, rect)| (*spot, *rect))
    }

    /// The same, from the corner of the search.
    pub(in crate::shell) fn picture_within(&self) -> Option<Rect> {
        self.lead_spot().map(|(_, rect)| rect)
    }

    /// Where the first picture of it lies on the canvas.
    pub(in crate::shell) fn first_picture(&self) -> Option<Rect> {
        self.lead_spot().map(|(_, rect)| self.world(rect))
    }

    /// The cover in the hand came out of it, and is drawn in its stead.
    pub(super) fn is_on_cover(&self, spot: Spot) -> bool {
        self.away.part() > super::UNSEEN && self.lead_spot().is_some_and(|(own, _)| own == spot)
    }

    /// The pictures its cover shows.
    pub(in crate::shell) fn covers(&self, count: usize) -> Vec<Arc<RenderImage>> {
        let all = self.lend().map(|lent| lent.pictures()).unwrap_or_default();
        let all = all.into_iter().map(|(_, ready)| ready.shared());
        all.filter(super::kept::shows).take(count).collect()
    }

    /// It is carried, and its cover stands for it, or it is back.
    pub(in crate::shell) fn in_hand(&mut self, away: bool, at_once: bool, cx: &mut Context<Self>) {
        self.away.turn(away, at_once);
        cx.notify();
    }

    #[cfg(test)]
    pub(in crate::shell) fn is_in_hand(&self) -> bool {
        self.away.part() > 0.
    }

    fn carried_picture(&self, spot: Spot) -> Option<(Still, f32)> {
        let still = match spot {
            Spot::Shot(i) => {
                let shot = self.sheet()?.shots.get(*self.laid.band.get(i)?)?;
                self.picture(Some(&shot.picture))
            }
            Spot::Piece(i) => self.still_of_piece(self.piece(i)?),
            _ => return None,
        };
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
        name: SharedString,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let carried = Carried { spot, id };
        let picture = self.carried_picture(spot);
        el.id(("found", id))
            .role(if self.has_page(spot) {
                Role::Link
            } else {
                Role::Button
            })
            .aria_label(match self.pick_of(spot) {
                Some(at) => format!("{name}, chosen as {}", at + 1).into(),
                None => name.clone(),
            })
            .cursor_pointer()
            // The canvas under it would start to choose cards with the same
            // press. Moving the view over it still works.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.canvas.read(cx).moves_by_hand() {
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
                // What came under the pointer meanwhile was not pressed.
                if !this.is_there(spot, id) {
                    return;
                }
                if e.modifiers().secondary(cx) {
                    if e.click_count() == 1 {
                        this.pick(spot, cx);
                    }
                } else if e.click_count() > 1 {
                    if this.has_page(spot) {
                        this.choose(spot, Wish::Whole, cx);
                    }
                } else {
                    this.press(spot, cx);
                }
            }))
            .when(self.is_loose(spot), |el| {
                el.on_drag(carried, move |_, _, _, cx| {
                    cx.new(|_| InHand {
                        name: name.clone(),
                        picture: picture.clone(),
                    })
                })
            })
    }

    /// Its buttons have room on it. On a chip, a figure or a price they would
    /// lie over what it says, or over what is next to it.
    pub(super) fn has_hold(&self, spot: Spot, rect: Rect) -> bool {
        let is_large = match spot {
            Spot::Page(_) | Spot::Shot(_) | Spot::Piece(_) => true,
            Spot::Side(g, _) => self
                .laid
                .sides
                .get(g)
                .is_some_and(|(kind, _)| *kind != super::place::Beside::Offers),
            _ => false,
        };
        let least = f32::from(size::control_s()) + 2. * f32::from(space::s4());
        is_large && rect.size.x >= 3. * least && rect.size.y >= least && self.has_page(spot)
    }

    /// Which one it is of those that were chosen, on its corner.
    pub(super) fn order(&self, spot: Spot, scale: Scale) -> Option<Div> {
        let number = self.pick_of(spot)? + 1;
        let (up, out) = match spot {
            // A figure ends where its words do, so it stands after them.
            Spot::Mark(_) => (0., Order::SIDE),
            _ => (Order::SIDE / 3., Order::SIDE / 3.),
        };
        let order = div().absolute().top(scale.at(-up)).right(scale.at(-out));
        Some(order.child(Order { number, scale }))
    }

    /// What can be done with all that was chosen, on one of them.
    fn picked_actions(&self, wide: f32, cx: &mut Context<Self>) -> Div {
        let act = |button: Button, act: fn(&mut Self, &mut Context<Self>)| {
            let weak = cx.weak_entity();
            let button = button.kind(ButtonKind::Usual).size(ButtonSize::Small);
            button.on_press(move |window: &mut Window, cx: &mut gpui::App| {
                cx.stop_propagation();
                let _ = weak.update(cx, |this, cx| {
                    this.focus.focus(window, cx);
                    act(this, cx);
                });
            })
        };
        let words = match self.picked.len() {
            1 => "Open".to_owned(),
            n => format!("Open {n}"),
        };
        let open = Button::new("together", words)
            .kind(ButtonKind::Usual)
            .spoken("Open beside each other");
        let note = Button::icon("note", Sign::Note, "Keep in a note").help_keys("N");
        let mark = Button::icon("bookmark", Sign::Bookmark, "Bookmark").help_keys("B");
        div()
            .flex()
            .gap(space::s4())
            .child(act(open, |this, cx| {
                this.open_picked(cx);
            }))
            .when(wide >= ALL_ACTS, |el| {
                el.child(act(note, |this, cx| this.note(cx)))
                    .child(act(mark, |this, cx| {
                        this.bookmark(cx);
                    }))
            })
    }

    /// What else a press can do with what the pointer is on, for a hand on
    /// the mouse: open it whole, keep it, and choose it with others.
    pub(super) fn actions(
        &self,
        spot: Spot,
        id: u64,
        wide: f32,
        scale: Scale,
        cx: &mut Context<Self>,
    ) -> Div {
        let act = |name: &'static str, sign, help: &'static str, keys: &'static str, wish: Wish| {
            let weak = cx.weak_entity();
            Button::icon(name, sign, help)
                .kind(ButtonKind::Usual)
                .size(ButtonSize::Small)
                .help_keys(keys)
                .on_press(move |window: &mut Window, cx: &mut gpui::App| {
                    // What lies under the button keeps its own press.
                    cx.stop_propagation();
                    let _ = weak.update(cx, |this, cx| {
                        if this.is_there(spot, id) {
                            this.focus.focus(window, cx);
                            this.choose(spot, wish, cx);
                        }
                    });
                })
        };
        let whole = act(
            "whole",
            Sign::Open,
            "Open whole, or click twice",
            if cfg!(windows) {
                "Shift Enter"
            } else {
                "⇧↩"
            },
            Wish::Whole,
        );
        let keep = act("keep", Sign::Add, "Keep in the workspace", "K", Wish::Keep);
        // Over a picture, or beside the name on a card. A row without one has
        // its price or its hours up there, and what an encyclopedia says fills
        // its lines: below them stands only whose words they are.
        let bare = match (spot, self.sheet()) {
            (Spot::Page(i), Some(sheet)) if self.in_cards() => self.tells(sheet, i),
            (Spot::Page(i), Some(sheet)) => sheet
                .pages
                .get(i)
                .is_some_and(|page| page.picture.is_none()),
            _ => false,
        };
        let film = match spot {
            Spot::Side(g, _) => (self.laid.sides.get(g))
                .is_some_and(|(kind, _)| *kind == super::place::Beside::Clips),
            Spot::Piece(i) => self.piece(i).is_some_and(|piece| piece.clip.is_some()),
            _ => false,
        };
        let place = if film {
            let (top, right) = ClipCard::BUTTONS;
            div().absolute().top(scale.at(top)).right(scale.at(right))
        } else {
            div().absolute().right(space::s4()).map(|el| match bare {
                true => el.bottom(space::s4()),
                false => el.top(space::s4()),
            })
        };
        if self.pick_of(spot).is_some() {
            // The number on the corner stays free.
            return place.mr(space::s12()).child(self.picked_actions(wide, cx));
        }
        let weak = cx.weak_entity();
        let pick = Button::icon("pick", Sign::Tick, "Choose, to open several at once")
            .kind(ButtonKind::Usual)
            .size(ButtonSize::Small)
            .help_keys(if cfg!(windows) {
                "Ctrl click"
            } else {
                "⌘ click"
            })
            .on_press(move |window: &mut Window, cx: &mut gpui::App| {
                cx.stop_propagation();
                let _ = weak.update(cx, |this, cx| {
                    if this.is_there(spot, id) {
                        this.focus.focus(window, cx);
                        this.pick(spot, cx);
                    }
                });
            });
        place
            .flex()
            .gap(space::s4())
            .when(wide >= ALL_ACTS, |el| el.child(pick))
            .child(whole)
            .when(self.is_loose(spot), |el| el.child(keep))
    }
}
