//! The window's own buttons, where the program draws them.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, InteractiveElement, IntoElement, ParentElement, Styled, Window,
    WindowControlArea,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, ActiveLook as _};

/// The window's own buttons, as Windows places them. The close button turns
/// the red that every window there has.
pub(super) fn captions(window: &Window, cx: &gpui::App) -> AnyElement {
    let look = cx.look();
    let button = |id: &'static str, sign: Sign, place: WindowControlArea| {
        let closes = place == WindowControlArea::Close;
        let danger = zephium_ui::look::platform::CLOSE_HOVER;
        div()
            .id(id)
            .w(size::caption_button())
            .h(size::rim() + size::field_bar())
            .flex()
            .items_center()
            .justify_center()
            .window_control_area(place)
            .map(|el| {
                if closes {
                    el.hover(move |style| style.bg(danger))
                } else {
                    el.hover(move |style| style.bg(look.fill.quiet_hover))
                }
            })
            .child(
                Glyph::new(sign)
                    .size(size::icon_s())
                    .color(look.ink.primary),
            )
    };
    let whole = if window.is_maximized() {
        Sign::WindowRestore
    } else {
        Sign::WindowFill
    };
    div()
        .absolute()
        .top_0()
        .right_0()
        .flex()
        .occlude()
        .child(button("min", Sign::Minus, WindowControlArea::Min))
        .child(button("max", whole, WindowControlArea::Max))
        .child(button("close", Sign::Close, WindowControlArea::Close))
        .into_any_element()
}
