//! What a private window says about itself on its canvas until something is
//! opened. Its name stands over the list, or beside the field without one.

use gpui::{
    div, AnyElement, Bounds, Context, IntoElement, ParentElement as _, Pixels, Styled as _,
};
use zephium_ui::parts::place::{Empty, PlaceHead};
use zephium_ui::parts::Typed as _;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::places::Panel;
use super::Shell;

impl Shell {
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
            Panel::Passwords => (
                "Passwords",
                "Not in a private window",
                "Your saved passwords are in your other windows.",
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

    /// Its empty canvas: what it is, and what it forgets.
    pub(super) fn render_private(
        &self,
        well: Bounds<Pixels>,
        fade: f32,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        div()
            .absolute()
            .opacity(fade)
            .left_0()
            .right_0()
            .bottom(super::blank::words_from(well))
            .flex()
            .flex_col()
            .items_center()
            .gap(space::s16())
            .child(
                div()
                    .step(text::display())
                    .text_color(look.ink.primary)
                    .child("Private"),
            )
            .child(
                div()
                    .h(size::control_m())
                    .step(text::body())
                    .text_color(look.ink.secondary)
                    .child(
                        "What you do here is forgotten when you close the window. \
                         Files you download stay.",
                    ),
            )
            .into_any_element()
    }
}
