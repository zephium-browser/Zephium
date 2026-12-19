//! What the window has to say on its own account, in its lower left corner.

use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement, Styled, Window,
};
use zephium_ui::parts::{covers, Button, ButtonKind, ButtonSize, Notice, Tone};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::space;

use super::{Command, Shell};

impl Shell {
    pub(super) fn render_notices(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let stopped = self
            .place
            .card()
            .is_some_and(|id| self.board.borrow().crashed.contains(&id));
        let mut notices = Vec::new();
        if let Some(message) = self.store.state.pending.warning {
            notices.push(Notice::new("warning", Sign::Warning, message).tone(Tone::Wait));
        }
        if let Some(message) = self.connected.message {
            let shell = cx.weak_entity();
            let close = Button::icon("notice-close", Sign::Close, "Close")
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on_press(move |_, cx| {
                    let _ = shell.update(cx, |this, cx| {
                        this.connected.message = None;
                        cx.notify()
                    });
                });
            notices.push(Notice::new("notice", Sign::Comment, message).action(close));
        }
        if stopped {
            let shell = cx.weak_entity();
            let reload = Button::new("reload-stopped", "Reload")
                .size(ButtonSize::Small)
                .on_press(move |window, cx| {
                    let _ = shell.update(cx, |this, cx| this.command(Command::Reload, window, cx));
                });
            let words = "This page stopped working";
            notices.push(
                Notice::new("stopped", Sign::Wrong, words)
                    .tone(Tone::Bad)
                    .action(reload),
            );
        }
        let covers = (!notices.is_empty()).then(|| covers("notices-cover", window, cx));
        div()
            .id("notices")
            .absolute()
            .left(space::s16())
            .bottom(space::s16())
            .max_w_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(space::s8())
            .children(covers)
            .children(notices)
            .into_any_element()
    }
}
