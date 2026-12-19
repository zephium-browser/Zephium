//! One thing that can be set: its name, what it does as it stands now, and
//! what changes it.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{Handler, Held, KeyHint, Touch, Typed};
use crate::material::{focus_ring, Edge, Lit, Reach, Relief};
use crate::tokens::{line, radius, size, space, text, ActiveLook};

/// The words are a sentence about the effect, so a change is read where it
/// was made.
#[derive(IntoElement)]
pub struct SettingRow {
    id: ElementId,
    lead: Option<AnyElement>,
    name: SharedString,
    about: Option<SharedString>,
    error: Option<SharedString>,
    control: Option<AnyElement>,
    under: Option<AnyElement>,
}

impl SettingRow {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            lead: None,
            name: name.into(),
            about: None,
            error: None,
            control: None,
            under: None,
        }
    }
    /// Who or what it is, before its name.
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = Some(about.into());
        self
    }
    /// Why the last change did not hold, in place of what it does.
    pub fn error(mut self, error: Option<impl Into<SharedString>>) -> Self {
        self.error = error.map(Into::into);
        self
    }
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }
    /// Something that needs the whole width, under the words.
    pub fn under(mut self, under: impl IntoElement) -> Self {
        self.under = Some(under.into_any_element());
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (about, ink) = match self.error {
            Some(error) => (Some(error), look.status.bad.text),
            None => (self.about, look.ink.tertiary),
        };
        div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.name.clone())
            .flex()
            .flex_col()
            .flex_none()
            .gap(space::s12())
            .px(space::s12())
            // A bare name needs less room than one with a sentence under it.
            .py(if about.is_some() || self.lead.is_some() {
                space::s8() + space::s2()
            } else {
                space::s2()
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s24())
                    .min_h(size::control_l())
                    .children(self.lead.map(|lead| {
                        // Nearer to its name than the control is.
                        div().flex_none().mr(-space::s12()).child(lead)
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(space::s2())
                            .child(
                                div()
                                    .step(text::label())
                                    .text_color(look.ink.primary)
                                    .child(self.name),
                            )
                            .children(about.map(|about| {
                                div()
                                    .max_w(size::ask())
                                    .step(text::small())
                                    .text_color(ink)
                                    .child(about)
                            })),
                    )
                    .children(self.control.map(|control| div().flex_none().child(control))),
            )
            .children(self.under)
    }
}

/// The keys of a command. A press on them listens for new ones.
#[derive(IntoElement)]
pub struct KeyPlate {
    id: ElementId,
    name: SharedString,
    keys: Option<SharedString>,
    listening: bool,
    press: Option<Handler>,
}

impl KeyPlate {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        keys: Option<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            keys,
            listening: false,
            press: None,
        }
    }
    pub fn listening(mut self, listening: bool) -> Self {
        self.listening = listening;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for KeyPlate {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let changes = self.press.is_some();
        let none = gpui::transparent_black();
        let tone = match (self.listening, changes) {
            (true, _) => look.fill.paper,
            (false, true) => warm.tone(none, look.fill.quiet, look.fill.quiet_pressed),
            (false, false) => none,
        };
        let edge = if self.listening {
            Edge::closed(look.focus, line::focus())
        } else {
            look.edge(Relief::Level, Reach::Control)
                .gain(if changes { warm.heat } else { 0. })
        };
        let words = |words: &'static str, ink| {
            div()
                .step(text::small())
                .text_color(ink)
                .child(words)
                .into_any_element()
        };
        let inside = match (self.listening, self.keys.clone()) {
            (true, _) => words("Press the new keys", look.ink.secondary),
            (false, Some(keys)) => KeyHint(keys).into_any_element(),
            (false, None) => words("No keys", look.ink.tertiary),
        };
        let spoken = match &self.keys {
            Some(keys) => format!("{}, {keys}", self.name),
            None => format!("{}, no keys", self.name),
        };
        let el = div()
            .id(self.id)
            .role(if changes { Role::Button } else { Role::Label })
            .aria_label(SharedString::from(spoken))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .h(size::control_m())
            .px(space::s8())
            .bg(tone)
            .lit(radius::row(), edge)
            .child(inside)
            .when(changes && touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::row(), &look))
            });
        if changes {
            touch.wire(el, self.press).into_any_element()
        } else {
            el.into_any_element()
        }
    }
}
