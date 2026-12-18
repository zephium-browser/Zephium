use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::{held, Handler, Held, KeyHint, Pointer, Touch, Typed};
use crate::glyph::{Glyph, Sign};
use crate::material::{Lit, Reach, Relief};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth, DISABLED};

/// One line of a menu.
#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    name: SharedString,
    sign: Option<Sign>,
    keys: Option<SharedString>,
    ticked: bool,
    submenu: bool,
    danger: bool,
    held: Held,
    press: Option<Handler>,
}

held!(MenuItem);

impl MenuItem {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            sign: None,
            keys: None,
            ticked: false,
            submenu: false,
            danger: false,
            held: Held::default(),
            press: None,
        }
    }
    pub fn sign(mut self, sign: Sign) -> Self {
        self.sign = Some(sign);
        self
    }
    pub fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.keys = Some(keys.into());
        self
    }
    pub fn ticked(mut self) -> Self {
        self.ticked = true;
        self
    }
    pub fn submenu(mut self) -> Self {
        self.submenu = true;
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for MenuItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let here = touch.pointer(cx) != Pointer::Away || touch.shows_focus(window);
        let words = if self.danger {
            look.status.bad.text
        } else {
            look.ink.primary
        };
        let sign_ink = match (self.danger, here) {
            (true, _) => words,
            (_, true) => look.ink.primary,
            _ => look.ink.secondary,
        };
        let tone = match (here, self.danger) {
            (true, true) => look.status.bad.wash,
            (true, false) => look.fill.hover,
            _ => gpui::transparent_black(),
        };
        let el = div()
            .id(self.id)
            .role(Role::MenuItem)
            .aria_label(self.name.clone())
            .flex()
            .items_center()
            .gap(space::S8)
            .h(size::MENU_ROW)
            .px(space::S8)
            .rounded(radius::inner(radius::CARD, space::S4 + space::S2 / 2.))
            .bg(if look.is_dark() || !here || self.danger {
                tone
            } else {
                look.fill.chosen
            })
            .step(text::BODY)
            .text_color(words)
            .whitespace_nowrap()
            .when(self.held.disabled, |el| el.opacity(DISABLED))
            .when_some(self.sign, |el, sign| {
                el.child(Glyph::new(sign).size(size::ICON_M).color(sign_ink))
            })
            .child(self.name)
            .child(div().flex_1().min_w(space::S16))
            .when(self.ticked, |el| {
                el.child(
                    Glyph::new(Sign::Tick)
                        .size(size::ICON_M)
                        .color(look.ink.primary),
                )
            })
            .when_some(self.keys, |el, keys| el.child(KeyHint(keys)))
            .when(self.submenu, |el| {
                el.child(
                    Glyph::new(Sign::Next)
                        .size(size::ICON_S)
                        .color(look.ink.tertiary),
                )
            });
        touch.wire(el, self.press)
    }
}

/// A menu's panel. Groups are told apart by room, with a quiet title where
/// one helps.
#[derive(IntoElement)]
pub struct Menu {
    width: Pixels,
    groups: Vec<(Option<SharedString>, Vec<MenuItem>)>,
}

impl Menu {
    pub fn new(width: Pixels) -> Self {
        Self {
            width,
            groups: Vec::new(),
        }
    }
    pub fn group(mut self, items: Vec<MenuItem>) -> Self {
        self.groups.push((None, items));
        self
    }
    pub fn titled(mut self, title: impl Into<SharedString>, items: Vec<MenuItem>) -> Self {
        self.groups.push((Some(title.into()), items));
        self
    }
}

impl RenderOnce for Menu {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .id("menu")
            .role(Role::Menu)
            .flex()
            .flex_col()
            .flex_none()
            .w(self.width)
            .p(space::S4 + space::S2 / 2.)
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .lit(radius::CARD, look.edge(Relief::Raised, Reach::Panel))
            .children(
                self.groups
                    .into_iter()
                    .enumerate()
                    .map(|(i, (title, items))| {
                        div()
                            .flex()
                            .flex_col()
                            .when(i > 0, |el| el.pt(space::S8))
                            .when_some(title, |el, title| {
                                el.child(
                                    div()
                                        .px(space::S8)
                                        .pt(space::S6)
                                        .pb(space::S2)
                                        .step(text::CAPTION)
                                        .text_color(look.ink.tertiary)
                                        .child(title),
                                )
                            })
                            .children(items)
                    }),
            )
    }
}

/// A few words about what the pointer rests on, with its keys.
#[derive(IntoElement)]
pub struct Tooltip {
    words: SharedString,
    keys: Option<SharedString>,
}

impl Tooltip {
    pub fn new(words: impl Into<SharedString>) -> Self {
        Self {
            words: words.into(),
            keys: None,
        }
    }
    pub fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.keys = Some(keys.into());
        self
    }
}

impl RenderOnce for Tooltip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::S8)
            .h(size::CONTROL_M)
            .pl(space::S12)
            .pr(if self.keys.is_some() {
                space::S6
            } else {
                space::S12
            })
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Card))
            .step(text::SMALL)
            .text_color(look.ink.primary)
            .whitespace_nowrap()
            .lit(radius::GROOVE, look.edge(Relief::Raised, Reach::Control))
            .child(self.words)
            .when_some(self.keys, |el, keys| el.child(KeyHint(keys)))
    }
}
