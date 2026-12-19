//! The cards you were on last, while Control is held.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, size as area, AnyElement, Context, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::card::{pane, pane_corner, PageCard};
use zephium_ui::parts::{covers, Lead, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Depth};

use super::field::card_sign;
use super::Shell;
use crate::model::CardId;

/// A card's picture is this much wider than high.
const SHAPE: f32 = 1.6;

fn tile_width() -> Pixels {
    size::peek() / 2.
}

impl Shell {
    /// Control and Tab: release Control to go to the card that is lit.
    pub(super) fn render_switcher(
        &self,
        room: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let at = self.switcher?;
        let look = cx.look();
        let list = self.recent_list();
        let around = (space::s12() + space::s16()) * 2.;
        let fit = ((room - around) / (tile_width() + space::s16())).max(1.) as usize;
        // The one that is lit is always among them.
        let from = (at + 1).saturating_sub(fit);
        let shown = list.iter().copied().enumerate().skip(from).take(fit);
        let tiles: Vec<_> = shown
            .map(|(i, id)| self.switcher_tile(id, i == at, cx))
            .collect();
        let covers = covers("switcher-covers", window, cx);
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("switcher")
                        .flex()
                        .flex_none()
                        .p(space::s12())
                        .bg(look.tone.overlay)
                        .shadow(look.shadow(Depth::Overlay))
                        .lit(radius::window(), look.edge(Relief::Raised, Reach::Panel))
                        .occlude()
                        .child(covers)
                        .children(tiles),
                )
                .into_any_element(),
        )
    }

    fn switcher_tile(&self, id: CardId, lit: bool, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let board = self.board.borrow();
        let face = board.faces.get(&id);
        let title = face.map(|face| face.title.clone()).unwrap_or_default();
        let sign = self.card(id).map_or(Sign::Page, |c| card_sign(&c.kind));
        let lead = face
            .and_then(|face| board.icon(id, face.site.as_deref()))
            .map_or(Lead::Sign(sign), Lead::Picture);
        let (wide, high) = (tile_width(), tile_width() / SHAPE);
        let picture = match board.media.picture(id) {
            Some(picture) => PageCard::picture(picture, area(wide, high)),
            None => div()
                .flex()
                .items_center()
                .justify_center()
                .w(wide)
                .h(high)
                .rounded(pane_corner())
                .bg(look.fill.quiet)
                .child(
                    Glyph::new(sign)
                        .size(size::icon_l())
                        .color(look.ink.tertiary),
                )
                .into_any_element(),
        };
        let ink = if lit {
            look.ink.primary
        } else {
            look.ink.secondary
        };
        div()
            .id(zephium_ui::element_id(
                b"swit",
                u128::from_be_bytes(id.bytes()),
            ))
            .role(gpui::Role::Button)
            .aria_label(title.clone())
            .flex()
            .flex_col()
            .flex_none()
            .gap(space::s8())
            .p(space::s8())
            .rounded(radius::inner(radius::window(), space::s12()) + space::s4())
            .when(lit, |el| el.bg(look.fill.quiet_on))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.switcher = None;
                    this.open_card(id, window, cx);
                }),
            )
            .child(pane(picture, pane_corner(), &look))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s6())
                    .w(wide)
                    .child(lead.draw(ink, &look))
                    .child(
                        div()
                            .min_w_0()
                            .one_line()
                            .step(text::small())
                            .text_color(ink)
                            .child(title),
                    ),
            )
            .into_any_element()
    }
}
