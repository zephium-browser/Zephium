//! The window's own buttons, where the program draws them.

#[cfg(not(windows))]
use gpui::prelude::FluentBuilder as _;
#[cfg(windows)]
use gpui::StatefulInteractiveElement as _;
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
        let el = div()
            .id(id)
            .w(size::caption_button())
            .h(size::rim() + size::field_bar())
            .flex()
            .items_center()
            .justify_center()
            .window_control_area(place);
        #[cfg(windows)]
        let (el, ink) = {
            let state = window.caption_state();
            let hot = state.hot == Some(place) && state.pressed.is_none_or(|held| held == place);
            let held = hot && state.pressed == Some(place);
            let name = match place {
                WindowControlArea::Min => "Minimize",
                WindowControlArea::Max if window.is_maximized() => "Restore",
                WindowControlArea::Max => "Maximize",
                WindowControlArea::Close => "Close",
                WindowControlArea::Drag => unreachable!(),
            };
            let el = el.role(gpui::Role::Button).aria_label(name).on_a11y_action(
                gpui::AccessibleAction::Click,
                move |_, window, _| {
                    window.invoke_caption(place);
                },
            );
            if let Some(colors) = state.contrast {
                let (fill, ink) = colors[usize::from(hot)];
                (el.bg(fill), ink)
            } else if hot && closes {
                let red = gpui::Hsla::from(danger);
                let fill = if held {
                    red.blend(look.fill.quiet_hover)
                } else {
                    red
                };
                let ink = if look.ink.primary.l > look.ink.on_ink.l {
                    look.ink.primary
                } else {
                    look.ink.on_ink
                };
                (el.bg(fill), ink)
            } else if hot {
                (
                    el.bg(if held {
                        look.fill.quiet_pressed
                    } else {
                        look.fill.quiet_hover
                    }),
                    look.ink.primary,
                )
            } else if window.is_window_active() {
                (el, look.ink.primary)
            } else {
                (el, look.ink.secondary)
            }
        };
        #[cfg(not(windows))]
        let (el, ink) = (
            el.map(|el| {
                if closes {
                    el.hover(move |style| style.bg(danger))
                } else {
                    el.hover(move |style| style.bg(look.fill.quiet_hover))
                }
            }),
            look.ink.primary,
        );
        el.child(Glyph::new(sign).size(size::icon_s()).color(ink))
    };
    let whole = if window.is_maximized() {
        Sign::WindowRestore
    } else {
        Sign::WindowFill
    };
    let strip = div().absolute().top_0().right_0().flex().occlude();
    #[cfg(windows)]
    let strip = {
        use gpui::{canvas, HitboxBehavior};
        use zephium_ui::tokens::space;
        // The head already reserves this gap before the buttons. Keep the
        // drag target independent of their widths and of the page's bounds.
        let strip = strip.id("windows-caption");
        let strip = if look.sidebar_cover < 1. && window.caption_state().contrast.is_none() {
            strip.child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |_, hitbox, window, _| {
                        window.paint_caption_backdrop(&hitbox, look.tone.material)
                    },
                )
                .absolute()
                .inset_0(),
            )
        } else {
            let solid = window
                .caption_state()
                .contrast
                .map_or(look.tone.material, |colors| colors[0].0);
            strip.bg(solid)
        };
        strip.child(
            div()
                .id("caption-drag")
                .w(space::s8())
                .h(size::rim() + size::field_bar())
                .window_control_area(WindowControlArea::Drag),
        )
    };
    strip
        .child(button("min", Sign::Minus, WindowControlArea::Min))
        .child(button("max", whole, WindowControlArea::Max))
        .child(button("close", Sign::Close, WindowControlArea::Close))
        .into_any_element()
}
