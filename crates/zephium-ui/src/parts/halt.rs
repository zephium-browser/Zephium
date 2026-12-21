//! A page that could not be shown, in its place: what happened, what it
//! means, and the one thing to do.

use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{Tone, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook};

#[derive(IntoElement)]
pub struct Halt {
    id: ElementId,
    sign: Sign,
    tone: Tone,
    name: SharedString,
    about: SharedString,
    address: Option<SharedString>,
    action: Option<AnyElement>,
    aside: Vec<AnyElement>,
    note: Option<SharedString>,
}

impl Halt {
    pub fn new(
        id: impl Into<ElementId>,
        sign: Sign,
        name: impl Into<SharedString>,
        about: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            sign,
            tone: Tone::Plain,
            name: name.into(),
            about: about.into(),
            address: None,
            action: None,
            aside: Vec::new(),
            note: None,
        }
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    /// What was asked for, so a wrong letter is seen.
    pub fn address(mut self, address: impl Into<SharedString>) -> Self {
        self.address = Some(address.into()).filter(|address: &SharedString| !address.is_empty());
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }
    /// A quieter way on.
    pub fn aside(mut self, aside: impl IntoElement) -> Self {
        self.aside.push(aside.into_any_element());
        self
    }
}

impl RenderOnce for Halt {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (wash, ink) = match self.tone {
            Tone::Plain => (look.fill.quiet, look.ink.secondary),
            Tone::Good => (look.status.good.wash, look.status.good.text),
            Tone::Wait => (look.status.wait.wash, look.status.wait.text),
            Tone::Bad => (look.status.bad.wash, look.status.bad.text),
        };
        div()
            .id(self.id)
            .role(Role::Alert)
            .aria_label(SharedString::from(format!("{}. {}", self.name, self.about)))
            .flex()
            .flex_col()
            .items_start()
            .w(size::ask())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(size::table_row())
                    .rounded(radius::card())
                    .bg(wash)
                    .child(Glyph::new(self.sign).size(size::icon_l()).color(ink)),
            )
            .child(
                div()
                    .pt(space::s16() + space::s4())
                    .step(text::heading())
                    .text_color(look.ink.primary)
                    .child(self.name),
            )
            .child(
                div()
                    .pt(space::s6())
                    .step(text::reading())
                    .text_color(look.ink.secondary)
                    .child(self.about),
            )
            .children(self.address.map(|address| {
                div()
                    .max_w_full()
                    .pt(space::s8())
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child(address)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .pt(space::s24())
                    .children(self.action)
                    .children(self.aside),
            )
            .children(self.note.map(|note| {
                div()
                    .max_w_full()
                    .pt(space::s12())
                    .step(text::small())
                    .text_color(look.ink.secondary)
                    .child(note)
            }))
    }
}
