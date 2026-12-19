//! One download in a short list.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::{Progress, Tone, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{space, text, ActiveLook};

/// A file on its way or here: its name, where it stands and how much of it
/// has come.
#[derive(IntoElement)]
pub struct DownloadRow {
    id: ElementId,
    sign: Sign,
    tone: Tone,
    name: SharedString,
    detail: Option<(SharedString, bool)>,
    part: Option<f32>,
    actions: Vec<AnyElement>,
    answers: Vec<AnyElement>,
}

impl DownloadRow {
    pub fn new(
        id: impl Into<ElementId>,
        sign: Sign,
        tone: Tone,
        name: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            sign,
            tone,
            name: name.into(),
            detail: None,
            part: None,
            actions: Vec::new(),
            answers: Vec::new(),
        }
    }
    /// `whole`: it is a warning, so it runs over as many lines as it needs.
    pub fn detail(mut self, detail: impl Into<SharedString>, whole: bool) -> Self {
        self.detail = Some((detail.into(), whole));
        self
    }
    pub fn part(mut self, part: f32) -> Self {
        self.part = Some(part);
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn answer(mut self, answer: impl IntoElement) -> Self {
        self.answers.push(answer.into_any_element());
        self
    }
}

impl RenderOnce for DownloadRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let ink = match self.tone {
            Tone::Plain => look.ink.secondary,
            Tone::Good => look.status.good.text,
            Tone::Wait => look.status.wait.text,
            Tone::Bad => look.status.bad.text,
        };
        div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.name.clone())
            .flex()
            .flex_none()
            .items_start()
            .gap(space::s8() + space::s2())
            .px(space::s8())
            .py(space::s6())
            .child(
                div()
                    .pt(space::s2() / 2.)
                    .child(Glyph::new(self.sign).color(ink)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .one_line()
                            .step(text::body())
                            .text_color(look.ink.primary)
                            .child(self.name),
                    )
                    .when_some(self.detail, |el, (detail, whole)| {
                        el.child(
                            div()
                                .step(text::small())
                                .figures()
                                .text_color(look.ink.tertiary)
                                .when(!whole, |el| el.one_line())
                                .child(detail),
                        )
                    })
                    .when_some(self.part, |el, part| {
                        el.child(div().pt(space::s6()).child(Progress::new(part)))
                    })
                    .when(!self.answers.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(space::s4())
                                .pt(space::s6())
                                .children(self.answers),
                        )
                    }),
            )
            .children(self.actions)
    }
}
