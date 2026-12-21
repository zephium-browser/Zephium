//! A short reading of the current run. The whole document stays on the canvas.
use super::{Place, Shell};
use crate::shell::answer::{Now, Running};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Pixels, SharedString, Styled, Window,
};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Depth};

impl Shell {
    fn field_reply(&self) -> Option<&Running> {
        let run = self.running.as_ref()?;
        let agent = &self.connected.agent;
        (self.place == Place::Canvas
            && !self.field.open
            && agent.preview == Some(run.view.id)
            && agent.page.is_none()
            && !matches!(run.view.now, Now::NotSetUp))
        .then_some(run)
    }

    /// Keep a finished reply in one place until its run is opened.
    pub(in crate::shell) fn answer_in_field(&self) -> bool {
        self.field_reply()
            .is_some_and(|run| matches!(run.view.now, Now::Done(_)))
    }

    pub(in crate::shell) fn reply_height(&self) -> Pixels {
        let Some(run) = self.field_reply() else {
            return px(0.);
        };
        let lines = if matches!(
            run.view.now,
            Now::Done(_) | Now::Failed { .. } | Now::Stopped(_)
        ) {
            2.
        } else {
            1.
        };
        space::s12() * 3. + text::reading().line * lines + space::s8() + size::control_s()
    }

    pub(in crate::shell) fn dismiss_reply(&mut self, cx: &mut Context<Self>) -> bool {
        if self.field_reply().is_none() {
            return false;
        }
        // Closing the short answer leaves the run folded. Never pull a
        // person who has moved elsewhere on the canvas back to its card.
        if self.answer_in_field() && !self.canvas.read(cx).touched() && self.fold_agent(cx) {
            return true;
        }
        self.connected.agent.preview = None;
        cx.notify();
        true
    }

    pub(in crate::shell) fn open_reply(
        &mut self,
        serial: u64,
        further: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.field_reply().is_none_or(|r| r.view.id != serial) {
            return;
        }
        let a = &self.connected.agent;
        let Some(key) = a.key.filter(|k| k.scope() == self.store.state.canvas.scope) else {
            return;
        };
        let selection = a.answer.filter(|_| a.done).and_then(|card| {
            let changed = *self.store.state.canvas.bindings.cards.get(&card)?;
            Some(crate::pages::runs::Selection {
                card,
                changed,
                quote: None,
            })
        });
        let Some(id) = self.session_card(key.run) else {
            return;
        };
        self.connected.agent.preview = None;
        self.fold_map(cx);
        self.focus_run(Some(id), cx);
        self.focus_canvas(w, cx);
        self.face_answer(cx);
        if further && let Some(answer) = selection {
            self.new_field(w, cx);
            self.field.agent = Some(true);
            self.field.attached = vec![answer];
            self.suggest(cx);
        }
    }

    pub(super) fn reply_card(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let run = self.field_reply()?;
        let serial = run.view.id;
        let a = &self.connected.agent;
        let look = cx.look();
        let done = matches!(run.view.now, Now::Done(_)) && a.done && a.answer.is_some();
        let words: SharedString = match &run.view.now {
            Now::Starting => "Getting started".into(),
            Now::Stopping => "Stopping".into(),
            Now::Working(s) | Now::Stopped(s) | Now::Failed { what: s, .. } => s.clone(),
            Now::NeedsPage(_) => a.projected.as_ref().map_or_else(
                || "Waiting for a page".into(),
                |row| row.status.clone().into(),
            ),
            Now::Done(s) => self
                .answer_layer
                .read(cx)
                .doc
                .as_ref()
                .filter(|(doc, _)| Some(doc.card) == a.answer)
                .and_then(|(doc, _)| doc.preview())
                .or_else(|| {
                    self.store
                        .state
                        .attention
                        .outcomes
                        .get(&a.key?.run)
                        .map(|o| o.line.clone().into())
                })
                .unwrap_or_else(|| s.clone()),
            Now::NotSetUp => return None,
        };
        let button = |id: &'static str, text: &'static str, further| {
            Button::new(id, text)
                .size(ButtonSize::Small)
                .kind(if further {
                    ButtonKind::Usual
                } else {
                    ButtonKind::Bare
                })
                .on_press(self.on_shell(cx, move |s, w, cx| s.open_reply(serial, further, w, cx)))
        };
        let close = Button::icon("close-reply", Sign::Close, "Dismiss answer")
            .kind(ButtonKind::Bare)
            .size(ButtonSize::Small)
            .on_press(self.on_shell(cx, move |s, _, cx| {
                if s.connected.agent.preview == Some(serial) {
                    s.dismiss_reply(cx);
                }
            }));
        let actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s4())
            .when(done, |el| {
                el.child(button("continue-reply", "Follow up", true))
            })
            .when(a.key.is_some() && a.start.is_none(), |el| {
                el.child(button("open-reply", "Open run", false))
            })
            .child(div().flex_1())
            .child(close);
        Some(
            div()
                .id("field-reply")
                .size_full()
                .flex()
                .flex_col()
                .justify_between()
                .bg(look.tone.raised)
                .rounded(radius::card())
                .shadow(look.shadow(Depth::Control))
                .py(space::s12())
                .px(space::s12())
                .gap(space::s8())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .px(space::s4())
                        .step(text::reading())
                        .lines(
                            if done || matches!(run.view.now, Now::Failed { .. } | Now::Stopped(_))
                            {
                                2
                            } else {
                                1
                            },
                        )
                        .text_color(if done {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        })
                        .child(words),
                )
                .child(actions)
                .into_any_element(),
        )
    }
}
