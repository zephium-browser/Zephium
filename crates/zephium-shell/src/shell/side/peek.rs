//! Another workspace without going there: one picture of what is in it.

use std::sync::Arc;

use gpui::{
    canvas, div, fill, point, px, size as area, AnyElement, App, Bounds, Corners, Div, FontWeight,
    IntoElement, ParentElement, Pixels, RenderImage, SharedString, Styled, Window,
};
use zephium_canvas::model::Rect;
use zephium_ui::material::Outline;
use zephium_ui::parts::card::{close, frame, pane, pane_corner, pane_edge, piece, Hold};
use zephium_ui::parts::Typed as _;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Look};

use super::names::chosen;
use crate::model::{self as m, CanvasBounds as _, CardKind, Scope, WorkspaceId};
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
    pub name: String,
    pub cards: Vec<PeekCard>,
}

impl Shell {
    /// What a quick look at another workspace shows.
    pub(in crate::shell) fn peek(&self, w: WorkspaceId) -> Peek {
        let snap = self.store.snapshot(Scope {
            space: self.store.state.scope.space,
            workspace: Some(w),
        });
        let board = self.board.borrow();
        let (name, cards) = match snap.ok().and_then(|s| s.canvas.as_ref()) {
            Some(c) => (
                chosen(&c.workspace.name)
                    .unwrap_or(c.workspace.title())
                    .to_owned(),
                c.cards
                    .iter()
                    .map(|card| {
                        let site = match self.store.content(card.kind) {
                            Some(m::Content::Page { url }) => crate::media::site(&url),
                            _ => None,
                        };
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
                            sign: sign_of(card.kind),
                        }
                    })
                    .collect(),
            ),
            None => (String::new(), vec![]),
        };
        Peek { name, cards }
    }
}

fn sign_of(kind: CardKind) -> Sign {
    crate::shell::field::card_sign(kind)
}

/// How a workspace is shown at a glance.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::shell) enum Glance {
    /// Everything where it lies.
    Map,
    /// Its largest picture, with the next two beside it.
    Cover,
}

impl Peek {
    fn count(&self) -> SharedString {
        match self.cards.len() {
            0 => "Empty".into(),
            1 => "1 card".into(),
            n => format!("{n} cards").into(),
        }
    }

    /// The workspace as a piece `width` wide: its picture, its name and how
    /// much is in it.
    pub(in crate::shell) fn tile(
        &self,
        glance: Glance,
        width: Pixels,
        hold: Hold,
        look: &Look,
    ) -> Div {
        const PICTURE: f32 = 0.6;
        let inside = width - frame() * 2.;
        let cards = self.cards.clone();
        let painted = *look;
        let picture = canvas(
            |_, _, _| {},
            move |at, _, window, cx| {
                let many = cards.iter().filter(|card| card.picture.is_some()).count();
                match glance {
                    Glance::Cover if many > 0 => paint_cover(at, &cards, &painted, window),
                    _ => paint_map(at, &cards, &painted, window, cx),
                }
            },
        )
        .w(inside)
        .h((inside * PICTURE).round());
        let picture = pane(picture, pane_corner(), look)
            .rounded(pane_corner())
            .bg(look.tone.well);
        let words = div()
            .flex()
            .items_center()
            .gap(space::s8())
            .h(size::control_m())
            .px(space::s8())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .step(text::label())
                    .text_color(look.ink.primary)
                    .child(self.name.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child(self.count()),
            );
        let tile = piece(hold, look)
            .w(width)
            .p(frame())
            .child(picture)
            .child(words);
        close(tile, hold, look)
    }
}

/// The quick look beside the sidebar.
pub(super) fn quick_look(peek: &Peek, cx: &App) -> AnyElement {
    let look = cx.look();
    div()
        .pl(space::s12())
        .pb(space::s16())
        .child(peek.tile(Glance::Map, size::peek(), Hold::default(), &look))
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
    let pad = space::s12();
    let room = (within.size.width - pad * 2., within.size.height - pad * 2.);
    let near = (f32::from(room.0) / all.size.x)
        .min(f32::from(room.1) / all.size.y)
        .min(LARGEST);
    let from = point(
        within.center().x - px(all.size.x * near / 2.),
        within.center().y - px(all.size.y * near / 2.),
    );
    for card in cards {
        let off = point(
            px((card.rect.origin.x - all.origin.x) * near),
            px((card.rect.origin.y - all.origin.y) * near),
        );
        let at = Bounds::new(
            from + off,
            area(px(card.rect.size.x * near), px(card.rect.size.y * near)),
        );
        let corner = (radius::card() * near).max(px(2.));
        paint_card(at, corner, card, look, window);
        if card.picture.is_some() {
            continue;
        }
        // No picture yet: its mark, and its name where there is room.
        let side = (at.size.height * 0.34).clamp(space::s8(), size::icon_l());
        let named = f32::from(at.size.width) > NAMED.0 && f32::from(at.size.height) > NAMED.1;
        let step = text::caption();
        let mut mark = at.center() - point(side / 2., side / 2.);
        if named {
            mark.y -= step.line / 2.;
        }
        let mark = Bounds::new(mark, area(side, side));
        match &card.icon {
            Some(icon) => {
                let corners = Corners::all(radius::mark());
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
            let room = f32::from(at.size.width - space::s8() * 2.);
            paint::line(
                window,
                cx,
                &card.title,
                point(at.left() + space::s8(), mark.bottom() + space::s2()),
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

fn paint_cover(within: Bounds<Pixels>, cards: &[PeekCard], look: &Look, window: &mut Window) {
    /// How much of the width the smaller pictures take.
    const BESIDE: f32 = 0.36;
    let size_of = |card: &PeekCard| card.rect.size.x * card.rect.size.y;
    let mut shown: Vec<_> = cards.iter().filter(|card| card.picture.is_some()).collect();
    shown.sort_by(|a, b| size_of(b).total_cmp(&size_of(a)));
    let Some((lead, rest)) = shown.split_first() else {
        return;
    };
    let rest = &rest[..rest.len().min(2)];
    let (pad, gap) = (space::s8(), space::s6());
    let room = within.inset(pad);
    let beside = if rest.is_empty() {
        px(0.)
    } else {
        (room.size.width * BESIDE).floor() + gap
    };
    let corner = radius::badge();
    let large = area(room.size.width - beside, room.size.height);
    paint_card(Bounds::new(room.origin, large), corner, lead, look, window);
    let many = rest.len() as f32;
    let high = (room.size.height - gap * (many - 1.).max(0.)) / many.max(1.);
    for (i, card) in rest.iter().enumerate() {
        let at = point(
            room.left() + large.width + gap,
            room.top() + (high + gap) * i as f32,
        );
        let at = Bounds::new(at, area(beside - gap, high));
        paint_card(at, corner, card, look, window);
    }
}
