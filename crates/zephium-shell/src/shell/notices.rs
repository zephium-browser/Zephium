//! What the window says by itself: something that could not be done, changes
//! that are not saved yet, and a page that stopped.

use std::time::Duration;

use gpui::{
    div, point, px, size as area, AnyElement, Bounds, Context, IntoElement, ParentElement, Pixels,
    Styled,
};
use zephium_ui::parts::{Button, ButtonSize, Notice, Tone};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use super::ask::measured;
use super::Shell;

/// Long enough to read twice.
const STAYS: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(super) struct Notices {
    message: Option<(gpui::SharedString, Sign, gpui::Task<()>)>,
    pub(super) app_tab: Option<(crate::model::CardId, u64)>,
    pub(super) undo_space: Option<crate::model::SpaceId>,
    pub(super) undo_seen: Option<(zephium_host::product::ResourceId, String)>,
    height: std::rc::Rc<std::cell::Cell<f32>>,
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl Notices {
    pub(super) fn quiet(&self) -> bool {
        self.message.is_none()
    }
}

impl Shell {
    /// Says something once; it leaves by itself.
    pub(super) fn notice(&mut self, message: &'static str, cx: &mut Context<Self>) {
        self.say_once(message.into(), Sign::Wrong, cx);
    }

    pub(super) fn confirmed(&mut self, message: &'static str, cx: &mut Context<Self>) {
        self.say_once(message.into(), Sign::Tick, cx)
    }

    pub(super) fn say_once(
        &mut self,
        message: gpui::SharedString,
        sign: Sign,
        cx: &mut Context<Self>,
    ) {
        let leaves = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |this, cx| this.quiet(cx));
        });
        self.notices.app_tab = None;
        self.notices.undo_space = None;
        self.notices.undo_seen = None;
        self.notices.message = Some((message, sign, leaves));
        cx.notify();
    }

    pub(super) fn quiet(&mut self, cx: &mut Context<Self>) {
        self.notices.app_tab = None;
        self.notices.undo_space = None;
        self.notices.undo_seen = None;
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
        let said = self
            .notices
            .message
            .as_ref()
            .map(|(words, sign, _)| (words.clone(), *sign));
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
        // A notice can arrive between aiming at a tool and pressing it.
        // Leave the island's current footprint clear as it grows or folds.
        let foot = self.island_bounds.map_or(foot, |island| {
            let above = space::s16() + island.size.height + space::s8();
            foot.max(above.min(px(ch) - height - space::s8()))
        });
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
            .children(said.map(|(words, sign)| {
                let notice = Notice::new("said", sign, words).width(width);
                if let Some((id, epoch)) = self.notices.app_tab {
                    return notice.action(
                        Button::new("workspace-tab", "Open tab")
                            .size(ButtonSize::Small)
                            .on_press(self.on_shell(cx, move |s, _, cx| {
                                s.quiet(cx);
                                if s.open_page_id() == Some(id)
                                    && s.front.tools.epoch == epoch
                                    && s.store.state.canvas.app(id).is_some()
                                    && let Some(url) = s.page_state(id).map(|p| p.url.clone())
                                    && (url.starts_with("https://") || url.starts_with("http://"))
                                {
                                    s.open_page(url, crate::model::Origin::Field);
                                }
                            })),
                    );
                }
                if let Some(id) = self.notices.undo_space {
                    return notice.action(
                        Button::new("space-undo", "Undo")
                            .size(ButtonSize::Small)
                            .on_press(self.on_shell(cx, move |s, w, cx| {
                                if s.store
                                    .state
                                    .places
                                    .removed_space
                                    .as_ref()
                                    .is_some_and(|v| v.0 == id)
                                {
                                    s.restore_space(w, cx)
                                }
                            })),
                    );
                }
                if let Some((task, id)) = &self.notices.undo_seen {
                    let (task, id) = (*task, id.clone());
                    return notice.action(
                        Button::new("undo-seen", "Undo")
                            .size(ButtonSize::Small)
                            .on_press(self.on_shell(cx, move |s, _, cx| {
                                s.quiet(cx);
                                s.undo_seen(task, &id, cx);
                            })),
                    );
                }
                notice.action(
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
}
