//! What the window says by itself: something that could not be done, changes
//! that are not saved yet, and a page that stopped.

use std::time::Duration;

use gpui::{
    div, point, px, size as area, AnyElement, Bounds, Context, IntoElement, ParentElement, Pixels,
    Styled,
};
use zephium_ui::parts::{Ask, Button, ButtonKind, ButtonSize, Notice, Tone};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use super::ask::measured;
use super::{Command, Shell};

/// Long enough to read twice.
const STAYS: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(super) struct Notices {
    message: Option<(&'static str, gpui::Task<()>)>,
    height: std::rc::Rc<std::cell::Cell<f32>>,
}

impl Shell {
    /// Says something once; it leaves by itself.
    pub(super) fn notice(&mut self, message: &'static str, cx: &mut Context<Self>) {
        let leaves = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |this, cx| this.quiet(cx));
        });
        self.notices.message = Some((message, leaves));
        cx.notify();
    }

    pub(super) fn quiet(&mut self, cx: &mut Context<Self>) {
        self.notices.message = None;
        cx.notify();
    }

    /// Both lines in the middle of the content's foot, over a bar that may
    /// stand there.
    pub(super) fn render_notices(
        &self,
        cw: f32,
        ch: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let unsaved = self.store.state.pending.warning;
        let said = self.notices.message.as_ref().map(|(words, _)| *words);
        if unsaved.is_none() && said.is_none() {
            return None;
        }
        let width = size::ask().min(px(cw) - space::s24());
        let foot = if self.flow.grab.is_some() {
            size::table_row() + space::s32() + space::s12()
        } else {
            space::s16()
        };
        let shell = cx.entity().downgrade();
        let tall = self.notices.height.clone();
        let height = px(tall.get()).max(size::control_l());
        let at = point((px(cw) - width) / 2., px(ch) - foot - height);
        let el = div()
            .absolute()
            .left(at.x)
            .bottom(foot)
            .w(width)
            .flex()
            .flex_col()
            .gap(space::s8())
            .children(unsaved.map(|words| {
                Notice::new("unsaved", Sign::Warning, words)
                    .tone(Tone::Wait)
                    .width(width)
            }))
            .children(said.map(|words| {
                Notice::new("said", Sign::Wrong, words).width(width).action(
                    Button::icon("notice", Sign::Close, "Close")
                        .size(ButtonSize::Small)
                        .on_press(move |_, cx| {
                            let _ = shell.update(cx, |this, cx| this.quiet(cx));
                        }),
                )
            }))
            .child(measured(tall))
            .into_any_element();
        Some((el, Bounds::new(at, area(width, height))))
    }

    /// Over the place of a page whose process ended.
    pub(super) fn render_stopped(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.place.card()?;
        if !self.board.borrow().crashed.contains(&open) || self.places.open.is_some() {
            return None;
        }
        let shell = cx.entity().downgrade();
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Ask::new("page-stopped", Sign::Wrong, "This page stopped working")
                        .tone(Tone::Bad)
                        .means("What you wrote on it may be lost. Nothing else was touched.")
                        .width(size::ask())
                        .answer(
                            Button::new("reload-stopped", "Reload")
                                .kind(ButtonKind::Main)
                                .on_press(move |window, cx| {
                                    let _ = shell.update(cx, |this, cx| {
                                        this.command(Command::Reload, window, cx)
                                    });
                                }),
                        ),
                )
                .into_any_element(),
        )
    }
}
