//! One thing that can be set: its name, what it does as it stands now, and
//! what changes it.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{Button, ButtonSize, Handler, Held, KeyHint, Touch, Typed};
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
    quiet: Option<AnyElement>,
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
            quiet: None,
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
    /// Before the control, and only seen while the row is pointed at or the
    /// keyboard is in it. It has its room all the time, so nothing moves.
    pub fn quiet(mut self, quiet: impl IntoElement) -> Self {
        self.quiet = Some(quiet.into_any_element());
        self
    }
    /// Something that needs the whole width, under the words.
    pub fn under(mut self, under: impl IntoElement) -> Self {
        self.under = Some(under.into_any_element());
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let row = self.quiet.is_some().then(|| {
            let id = (self.id.clone(), "row");
            let row = window.use_keyed_state(id, cx, |_, cx| cx.focus_handle());
            row.read(cx).clone()
        });
        let quiet = self.quiet.map(|quiet| {
            let within = row.as_ref().is_some_and(|r| r.contains_focused(window, cx));
            let within = within && window.last_input_was_keyboard();
            div()
                .flex_none()
                .when(!within, |el| {
                    el.opacity(0.).group_hover("setting", |el| el.opacity(1.))
                })
                .child(quiet)
        });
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
            .gap(space::s8())
            .px(space::s12())
            .when_some(row, |el, row| el.group("setting").track_focus(&row))
            .child(
                div()
                    .flex()
                    // A wide control goes under the words where both have no
                    // room beside each other.
                    .flex_wrap()
                    .items_center()
                    .gap_x(space::s24())
                    .gap_y(space::s8())
                    .min_h(size::control_m())
                    .children(self.lead.map(|lead| {
                        // Nearer to its name than the control is.
                        div().flex_none().mr(-space::s12()).child(lead)
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(size::menu_choices())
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
                    .children(self.control.map(|control| {
                        div()
                            .flex()
                            .flex_none()
                            .max_w_full()
                            .ml_auto()
                            .items_center()
                            .gap(space::s4())
                            .children(quiet)
                            .child(control)
                    })),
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
        if let (None, false, Some(press)) = (&self.keys, self.listening, &self.press) {
            let press = press.clone();
            return Button::new(self.id, "Add")
                .spoken(format!("{}, add a shortcut", self.name))
                .size(ButtonSize::Small)
                .on_press(move |window, cx| press(window, cx))
                .into_any_element();
        }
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
            (true, _) => words("Press the shortcut", look.ink.secondary),
            (false, Some(keys)) => KeyHint(keys).into_any_element(),
            (false, None) => words("None", look.ink.tertiary),
        };
        let spoken = match &self.keys {
            Some(keys) => format!("{}, {keys}", self.name),
            None => format!("{}, no shortcut", self.name),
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
