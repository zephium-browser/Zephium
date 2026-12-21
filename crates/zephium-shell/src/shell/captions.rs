//! The window's own buttons, where the program draws them.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, WindowControlArea,
};
use zephium_ui::look::platform::{CLOSE_HOVER, CLOSE_PRESSED};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, ActiveLook as _};

/// The window's own buttons, as Windows places them. The close button turns
/// the red that every window there has.
pub(super) fn captions(window: &Window, cx: &gpui::App) -> AnyElement {
    let look = cx.look();
    let button = |id: &'static str, sign: Sign, place: WindowControlArea| {
        let icon = sign.svg(size::icon_s()).text_color(look.ink.primary);
        let button = div()
            .id(id)
            .w(size::caption_button())
            .h(size::rim() + size::field_bar())
            .flex()
            .items_center()
            .justify_center()
            .window_control_area(place);
        if place == WindowControlArea::Close {
            button
                .group(id)
                .hover(|style| style.bg(CLOSE_HOVER))
                .active(|style| style.bg(CLOSE_PRESSED))
                .child(icon.when(!look.is_dark(), |icon| {
                    icon.group_hover(id, |style| style.text_color(look.ink.on_ink))
                }))
        } else {
            button
                .hover(|style| style.bg(look.fill.quiet_hover))
                .active(|style| style.bg(look.fill.quiet_pressed))
                .child(icon)
        }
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
