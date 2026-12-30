//! What else the words lead to: narrow rows of one height. And the few kinds
//! a list can be narrowed to.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ClickEvent, Div, ElementId, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled,
    Window,
};

use super::Do;
use crate::parts::{Button, ButtonKind, ButtonSize, Handler, Held, Pointer, Tooltip, Touch, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{size, space, text, ActiveLook};

type Pressed = std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What can be done, beside each other at the end of a row. While their keys
/// are `held` each shows its own.
pub(super) fn deeds(does: Vec<Do>, held: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .children(does.into_iter().map(|does| {
            let press = does.press;
            let button = Button::new(does.id, does.name)
                .size(ButtonSize::Medium)
                .kind(does.kind)
                .on_press(move |window, cx| press(window, cx));
            match does.kind {
                ButtonKind::Main | ButtonKind::Soft => button.keys(does.keys),
                _ => button.instead(does.keys, held),
            }
        }))
}

/// One thing. The one that is chosen is told apart by a quiet slip.
#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    name: SharedString,
    about: SharedString,
    lead: Option<AnyElement>,
    end: Option<AnyElement>,
    /// The key that means it, while a key for that is held.
    keys: Option<SharedString>,
    chosen: bool,
    over: bool,
    going: bool,
    does: Vec<Do>,
    held: bool,
    press: Option<Pressed>,
    more: Option<Handler>,
}

impl Row {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            about: "".into(),
            lead: None,
            end: None,
            keys: None,
            chosen: false,
            over: false,
            going: false,
            does: Vec::new(),
            held: false,
            press: None,
            more: None,
        }
    }
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = about.into();
        self
    }
    /// Drawn [`size::launcher_lead`] large.
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    pub fn end(mut self, end: Option<AnyElement>) -> Self {
        self.end = end;
        self
    }
    pub fn keys(mut self, keys: Option<SharedString>) -> Self {
        self.keys = keys;
        self
    }
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }
    /// It is done with, and still there.
    pub fn over(mut self, over: bool) -> Self {
        self.over = over;
        self
    }
    /// It runs.
    pub fn going(mut self, going: bool) -> Self {
        self.going = going;
        self
    }
    /// What can be done with it, while it is chosen. What is filled is what
    /// Return does.
    pub fn does(mut self, does: Vec<Do>) -> Self {
        self.does = does;
        self
    }
    /// Their keys are held.
    pub fn held(mut self, held: bool) -> Self {
        self.held = held;
        self
    }
    pub fn on_press(
        mut self,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.press = Some(std::rc::Rc::new(press));
        self
    }
    /// The other button of the pointer.
    pub fn on_more(mut self, more: Handler) -> Self {
        self.more = Some(more);
        self
    }
    pub fn height() -> Pixels {
        size::launcher_row()
    }
}

impl RenderOnce for Row {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let near = touch.pointer(cx) != Pointer::Away;
        let ink = match (self.over, self.chosen) {
            (true, _) => look.ink.tertiary,
            (_, true) => look.ink.primary,
            _ => look.ink.name,
        };
        let end = match self.keys {
            Some(keys) => Some(div().child(keys).into_any_element()),
            None => self.end,
        };
        let out = size::launcher_edge() - size::launcher_in();
        let does = self.does;
        // The last button shares the centre of the slip's end.
        let end = end.filter(|_| does.is_empty());
        let near_end = (Self::height() - ButtonSize::Medium.height()) / 2.;
        let el = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.name.clone())
            .aria_selected(self.chosen)
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(Self::height())
            .pl(out)
            .pr(if does.is_empty() {
                space::s12()
            } else {
                near_end
            })
            .rounded(super::inner())
            .when(self.chosen, |el| el.bg(look.fill.slip))
            .when(near && !self.chosen, |el| el.bg(look.fill.quiet))
            .step(text::about())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(size::launcher_lead())
                    .mr(size::launcher_words() - size::launcher_edge() - size::launcher_lead())
                    .children(self.lead),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(space::s8())
                    .child(
                        div()
                            .min_w_0()
                            .step(text::named())
                            .text_color(ink)
                            .one_line()
                            .child(self.name),
                    )
                    .when(self.going, |el| {
                        el.items_center().child(
                            div()
                                .flex_none()
                                .size(size::waits())
                                .rounded_full()
                                .bg(look.status.good.solid),
                        )
                    })
                    .when(!self.about.is_empty(), |el| {
                        el.child(
                            div()
                                // The name goes first where there is no room.
                                .flex_1()
                                .min_w(gpui::relative(0.2))
                                .text_color(look.ink.secondary)
                                .one_line()
                                .child(self.about),
                        )
                    }),
            )
            .children(end.map(|end| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .ml(space::s12())
                    .figures()
                    .text_color(look.ink.secondary)
                    .child(end)
            }))
            .when(!does.is_empty(), |el| {
                el.child(deeds(does, self.held).ml(space::s12()))
            })
            .when_some(self.more, |el, more| {
                el.on_mouse_down(MouseButton::Right, move |_, window, cx| more(window, cx))
            })
            .when_some(self.press, |el, press| {
                el.on_click(move |click, window, cx| press(click, window, cx))
            });
        touch.near(el)
    }
}

/// One of the kinds, at the end of the line.
#[derive(IntoElement)]
pub struct Choice {
    pub id: ElementId,
    pub name: SharedString,
    pub sign: Sign,
    pub on: bool,
    pub press: Handler,
}

impl RenderOnce for Choice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let near = touch.pointer(cx) != Pointer::Away;
        let ink = match (self.on, near) {
            (true, _) => look.ink.primary,
            (_, true) => look.ink.secondary,
            _ => look.ink.tertiary,
        };
        let help = Tooltip::new(self.name.clone());
        let el = div()
            .id(self.id)
            .role(Role::RadioButton)
            .tooltip(move |_, cx| help.clone().view(cx))
            .aria_label(self.name)
            .aria_selected(self.on)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(size::control_m())
            .rounded_full()
            .when(self.on, |el| el.bg(look.fill.slip))
            .child(Glyph::new(self.sign).size(size::icon_m()).color(ink));
        touch.wire(el, Some(self.press))
    }
}
