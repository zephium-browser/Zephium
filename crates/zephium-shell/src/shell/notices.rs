//! What the window has to say on its own account, in its lower left corner, and
//! the window's own buttons where the program draws them.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, Window,
    WindowControlArea,
};
use zephium_ui::parts::{Notice, Tone};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, ActiveLook as _};

use super::{Command, Shell};

impl Shell {
    pub(super) fn render_notices(&self, cx: &mut Context<Self>) -> AnyElement {
        let stopped = self
            .place
            .card()
            .is_some_and(|id| self.board.borrow().crashed.contains(&id));
        let reload = cx.weak_entity();
        let close = reload.clone();
        let mut notices = Vec::new();
        if let Some(message) = self.store.state.pending.warning {
            notices.push(Notice::new("warning", message).sign(Sign::Warning, Tone::Wait));
        }
        if let Some(message) = self.connected.message {
            notices.push(Notice::new("notice", message).on_close(move |_, cx| {
                let _ = close.update(cx, |this, cx| {
                    this.connected.message = None;
                    cx.notify()
                });
            }));
        }
        if stopped {
            let notice = Notice::new("stopped", "This page stopped working")
                .sign(Sign::Wrong, Tone::Bad)
                .act("Reload", move |window, cx| {
                    let _ = reload.update(cx, |this, cx| this.command(Command::Reload, window, cx));
                });
            notices.push(notice);
        }
        div()
            .absolute()
            .left(space::s16())
            .right(space::s16())
            .bottom(space::s16())
            .flex()
            .flex_col()
            .items_start()
            .gap(space::s8())
            .children(notices)
            .into_any_element()
    }
}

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
