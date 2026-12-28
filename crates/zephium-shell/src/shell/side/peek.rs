//! Another workspace without going there: one picture of what is in it.

use std::sync::Arc;

use gpui::{
    canvas, div, fill, point, px, size as area, AnyElement, App, Bounds, Corners, Div, FontWeight,
    IntoElement, ParentElement, Pixels, RenderImage, SharedString, Styled, Window,
};
use zephium_canvas::model::Rect;
use zephium_ui::material::Outline;
use zephium_ui::parts::card::{close_at, frame, pane, pane_corner, pane_edge, piece_at, Hold};
use zephium_ui::parts::Typed as _;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Look, Near};

use crate::model::{self as m, CanvasBounds as _, WorkspaceId};
use crate::shell::field::card_sign;
use crate::shell::{paint, Shell};

#[derive(Clone)]
pub(in crate::shell) struct PeekCard {
    rect: Rect,
    picture: Option<Arc<RenderImage>>,
    icon: Option<Arc<RenderImage>>,
    title: SharedString,
    sign: Sign,
}

#[derive(Clone)]
pub(in crate::shell) struct Peek {
    pub name: SharedString,
    pub cards: Vec<PeekCard>,
}

impl Shell {
    pub(super) fn page_peek(&self, id: m::CardId, cx: &App) -> AnyElement {
        let Some(card) = self.card(id) else {
            return div().into_any_element();
        };
        let board = self.board.borrow();
        let site = self.store.address(id).and_then(crate::media::site);
        let peek = Peek {
            name: self.card_row(card).name,
            cards: vec![PeekCard {
                rect: card.bounds.rect(),
                picture: board.media.picture(id),
                icon: board.icon(id, site.as_deref()),
                title: SharedString::default(),
                sign: if self.is_pdf(id) {
                    Sign::Pdf
                } else {
                    Sign::Page
                },
            }],
        };
        quick_look(&peek, cx)
    }
    /// What a quick look at another workspace shows.
    pub(in crate::shell) fn peek(&self, w: WorkspaceId) -> Peek {
        let board = self.board.borrow();
        // Asked for the first time, it is still on its way.
        let shown = self.preview(w);
        let mut active = self.store.state.places.active.iter();
        let name = active
            .find(|row| row.id == w)
            .map(|row| self.name_of(row))
            .unwrap_or_default();
        let cards = shown
            .map(|c| {
                c.cards
                    .iter()
                    .map(|card| {
                        let site = self.store.address(card.id).and_then(crate::media::site);
                        PeekCard {
                            rect: card.bounds.rect(),
                            picture: board.media.picture(card.id),
                            icon: board.icon(card.id, site.as_deref()),
                            title: board
                                .faces
                                .get(&card.id)
                                .map(|f| f.title.clone())
                                .filter(|t| !t.is_empty())
                                .unwrap_or_else(|| card.title.clone().into()),
                            sign: if self.is_pdf(card.id) {
                                Sign::Pdf
                            } else {
                                card_sign(&card.kind)
                            },
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        Peek { name, cards }
    }
}

/// The height of a board's picture, as a part of its width.
const PICTURE: f32 = 0.58;

impl Peek {
    /// The height of [`Self::tile`] this wide, on a canvas at its own size.
    pub(in crate::shell) fn height(width: Pixels) -> Pixels {
        ((width - frame() * 2.) * PICTURE).round() + size::control_m() + frame() * 2.
    }

    /// The workspace as a piece `width` wide: everything in it where it lies,
    /// its name and the optional description.
    pub(in crate::shell) fn tile(
        &self,
        width: Pixels,
        about: Option<SharedString>,
        hold: Hold,
        near: Near,
        look: &Look,
    ) -> Div {
        self.picture_tile(width, about, hold, near, look, true)
    }

    fn picture_tile(
        &self,
        width: Pixels,
        about: Option<SharedString>,
        hold: Hold,
        near: Near,
        look: &Look,
        cover: bool,
    ) -> Div {
        let inside = width - frame() * 2.;
        let cards = self.cards.clone();
        let painted = *look;
        let corner = near.of(pane_corner());
        let picture = canvas(
            |_, _, _| {},
            move |at, _, window, cx| {
                if cover && let Some(pic) = cards.iter().rev().find_map(|c| c.picture.clone()) {
                    paint::cover(window, at, Corners::all(corner), pic);
                } else {
                    paint_map(at, &cards, near, &painted, window, cx)
                }
            },
        )
        .w(near.of(inside))
        .h(near.of((inside * PICTURE).round()));
        let picture = pane(picture, corner, look)
            .rounded(corner)
            .bg(look.tone.well);
        let words = div()
            .flex()
            .items_center()
            .gap(near.of(space::s8()))
            .h(near.of(size::control_m()))
            .px(near.of(space::s8()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .step(near.step(text::label()))
                    .text_color(look.ink.primary)
                    .child(self.name.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .max_w(near.of(width * 0.6))
                    .one_line()
                    .step(near.step(text::small()))
                    .text_color(look.ink.tertiary)
                    .child(about.unwrap_or_default()),
            );
        let tile = piece_at(hold, near, look)
            .w(near.of(width))
            .p(near.of(frame()))
            .child(picture)
            .child(words);
        close_at(tile, hold, near, look)
    }
}

/// The quick look beside the sidebar.
pub(super) fn quick_look(peek: &Peek, cx: &App) -> AnyElement {
    let look = cx.look();
    div()
        .pl(space::s12())
        .pb(space::s16())
        .child(peek.picture_tile(
            size::peek(),
            None,
            Hold::default(),
            Near::HERE,
            &look,
            false,
        ))
        .into_any_element()
}

/// One card of a workspace, as small as it is there.
fn paint_card(
    at: Bounds<Pixels>,
    corner: Pixels,
    card: &PeekCard,
    look: &Look,
    window: &mut Window,
) {
    window.paint_quad(fill(at, look.tone.raised).corner_radii(corner));
    if let Some(picture) = &card.picture {
        paint::cover(window, at, Corners::all(corner), picture.clone());
    }
    let edge = pane_edge(look);
    Outline::rounded(at, corner).paint(&edge, window);
}

fn paint_map(
    within: Bounds<Pixels>,
    cards: &[PeekCard],
    near: Near,
    look: &Look,
    window: &mut Window,
    cx: &mut App,
) {
    /// Nothing is drawn larger than this, so one card does not fill it.
    const LARGEST: f32 = 0.4;
    /// The least room a name needs in a card.
    const NAMED: (f32, f32) = (90., 40.);
    let Some(all) = cards.iter().map(|card| card.rect).reduce(m::union) else {
        return;
    };
    let pad = near.of(space::s12());
    let room = (within.size.width - pad * 2., within.size.height - pad * 2.);
    let small = (f32::from(room.0) / all.size.x)
        .min(f32::from(room.1) / all.size.y)
        .min(LARGEST * near.0);
    let from = within.center() - point(px(all.size.x * small / 2.), px(all.size.y * small / 2.));
    for card in cards {
        let off = point(
            px((card.rect.origin.x - all.origin.x) * small),
            px((card.rect.origin.y - all.origin.y) * small),
        );
        let at = Bounds::new(
            from + off,
            area(px(card.rect.size.x * small), px(card.rect.size.y * small)),
        );
        let corner = (radius::card() * small).max(near.of(space::s2()));
        paint_card(at, corner, card, look, window);
        if card.picture.is_some() {
            continue;
        }
        // No picture yet: its mark, and its name where there is room.
        let side = (at.size.height * 0.34).clamp(near.of(space::s8()), near.of(size::icon_l()));
        let named = f32::from(at.size.width) > NAMED.0 * near.0
            && f32::from(at.size.height) > NAMED.1 * near.0;
        let step = near.step(text::caption());
        let mut mark = at.center() - point(side / 2., side / 2.);
        if named {
            mark.y -= step.line / 2.;
        }
        let mark = Bounds::new(mark, area(side, side));
        match &card.icon {
            Some(icon) => {
                let corners = Corners::all(near.of(radius::mark()));
                let _ = window.paint_image(mark, mark, corners, icon.clone(), 0, false);
            }
            None => card.sign.paint(
                mark.left(),
                mark.center().y,
                side,
                look.ink.tertiary,
                window,
                cx,
            ),
        }
        if named {
            let room = f32::from(at.size.width - near.of(space::s8()) * 2.);
            paint::line(
                window,
                cx,
                card.title.clone(),
                point(
                    at.left() + near.of(space::s8()),
                    mark.bottom() + near.of(space::s2()),
                ),
                paint::Text {
                    size: f32::from(step.size),
                    weight: FontWeight::MEDIUM,
                    color: look.ink.secondary,
                    max: room,
                },
            );
        }
    }
}
