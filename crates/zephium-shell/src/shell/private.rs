//! What a private window says about itself: in the field at any time, and on
//! its canvas until something is opened.

use gpui::{
    div, relative, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, StatefulInteractiveElement as _, Styled as _,
};
use zephium_ui::parts::place::{Empty, PlaceHead};
use zephium_ui::parts::{Statement, Tooltip, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::places::Panel;
use super::Shell;

impl Shell {
    /// The mark in the closed field, whatever the window shows.
    pub(super) fn private_mark(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.store.link.private {
            return None;
        }
        let look = cx.look();
        Some(
            div()
                .id("private")
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s4())
                .px(space::s6())
                .step(text::small())
                .text_color(look.ink.secondary)
                .child(
                    Glyph::new(Sign::Private)
                        .size(size::icon_s())
                        .color(look.ink.secondary),
                )
                .child("Private")
                .tooltip(|_, cx| {
                    Tooltip::new("Forgotten when this window closes. Downloads stay.").view(cx)
                })
                .into_any_element(),
        )
    }

    /// A place that only other windows have.
    pub(super) fn render_not_here(
        &mut self,
        panel: Panel,
        wide: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (name, says, about) = match panel {
            Panel::Settings => (
                "Settings",
                "This window follows your settings",
                "It takes them as they are and changes none. Open settings in a window that \
                 isn’t private.",
            ),
            Panel::Bookmarks => (
                "Bookmarks",
                "Nothing is kept here",
                "This window is private. Your bookmarks are in your other windows.",
            ),
            Panel::Extensions => (
                "Extensions",
                "None of them runs here",
                "This window is private. Your extensions are in your other windows.",
            ),
            _ => (
                "History",
                "Nothing is kept here",
                "This window is private. The pages you open in it are forgotten when it closes.",
            ),
        };
        self.place_frame(super::places::hands::At::Middle, "not-here", cx)
            .child(div().w(wide).mx_auto().child(PlaceHead::new(name)))
            .child(div().w(wide).mx_auto().child(Empty::new(says, about)))
            .into_any_element()
    }

    pub(super) fn render_private(&self, fade: f32) -> AnyElement {
        let note = Statement::new(
            Sign::Private,
            "This window is private",
            "When you close it, Zephium forgets everything you did in it.",
        )
        .fact("Forgotten", "Pages, searches, sign-ins and notes")
        .fact("Stays", "Files you download, in your downloads folder")
        .fact(
            "Not hidden",
            "Sites and your network can still see your visits",
        );
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .justify_center()
            .child(div().pt(relative(0.2)).opacity(fade).child(note))
            .into_any_element()
    }
}
