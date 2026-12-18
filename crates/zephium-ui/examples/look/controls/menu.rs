use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, size as area, App, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::slip::{Ground, Place, Slip};
use super::{Changed, Handler, Held, KeyHint, Pointer, Touch, Typed};
use crate::glyph::{Glyph, Sign};
use crate::material::{Lit, Reach, Relief};
use crate::motion::arrival;
use crate::tokens::{motion, radius, size, space, text, ActiveLook, Depth, DISABLED};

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
    /// Set by a menu that keeps one highlight for the pointer and the keys.
    active: Option<bool>,
    place: Option<Place>,
    held: Held,
    press: Option<Handler>,
}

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
            active: None,
            place: None,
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
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.held.disabled = disabled;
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
        let here = self
            .active
            .unwrap_or_else(|| touch.pointer(cx) != Pointer::Away || touch.shows_focus(window));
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
        let corner = radius::inner(radius::CARD, size::MENU_PAD);
        let slides = self.place.is_some();
        let slip = here && !self.danger && !slides;
        let el = div()
            .id(self.id)
            .role(Role::MenuItem)
            .aria_label(self.name.clone())
            .relative()
            .flex()
            .items_center()
            .gap(space::S8)
            .h(size::MENU_ROW)
            .px(space::S8)
            .rounded(corner)
            .when(here && self.danger && !slides, |el| {
                el.bg(look.status.bad.wash)
            })
            .when_some(self.place.filter(|_| here), |el, place| {
                el.child(place.here())
            })
            .when(slip, |el| {
                el.bg(look.menu_slip()).when(look.is_dark(), |el| {
                    el.lit(corner, look.edge(Relief::Raised, Reach::Panel))
                })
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

/// A group's title and its lines.
type Lines = (Option<SharedString>, Vec<MenuItem>);

/// A menu's panel. Groups are told apart by room, with a quiet title where
/// one helps.
#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    width: Pixels,
    groups: Vec<Lines>,
    /// From 0, as it leaves its button, to 1.
    open: f32,
    guide: Option<Guide>,
}

/// The one highlight of a menu in use.
struct Guide {
    active: Option<usize>,
    /// The pointer put it there, so it does not slide.
    at_once: bool,
    moved: Changed<usize>,
}

impl Menu {
    pub fn new(id: impl Into<ElementId>, width: Pixels) -> Self {
        Self {
            id: id.into(),
            width,
            groups: Vec::new(),
            open: 1.,
            guide: None,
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
    /// How far it has come out of its button.
    pub fn open(mut self, open: f32) -> Self {
        self.open = open;
        self
    }
    /// Keeps one highlight, on the line `active`. `moved` hears which line the
    /// pointer comes to.
    pub fn guided(
        mut self,
        active: Option<usize>,
        at_once: bool,
        moved: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.guide = Some(Guide {
            active,
            at_once,
            moved: Rc::new(moved),
        });
        self
    }

    const TITLE: Pixels = text::CAPTION.line;

    fn height(&self) -> Pixels {
        let mut height = size::MENU_PAD * 2.;
        for (i, (title, items)) in self.groups.iter().enumerate() {
            if i > 0 {
                height += space::S8;
            }
            if title.is_some() {
                height += space::S6 + Self::TITLE + space::S2;
            }
            height += size::MENU_ROW * items.len() as f32;
        }
        height
    }
}

impl RenderOnce for Menu {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let open = self.open;
        let whole = area(self.width, self.height());
        let grown = |whole: Pixels, from: f32| (whole * (from + (1. - from) * open)).round();
        let now = area(
            grown(whole.width, motion::MENU_FROM.0),
            grown(whole.height, motion::MENU_FROM.1),
        );
        let place = Place::default();
        let danger = self.guide.as_ref().is_some_and(|guide| {
            let mut lines = self.groups.iter().flat_map(|(_, items)| items);
            guide
                .active
                .and_then(|at| lines.nth(at))
                .is_some_and(|item| item.danger)
        });
        let slip = self.guide.as_ref().map(|guide| {
            Slip::new(
                (self.id.clone(), "slip"),
                &place,
                radius::inner(radius::CARD, size::MENU_PAD),
            )
            .ground(if danger { Ground::Danger } else { Ground::Menu })
            .at_once(guide.at_once)
        });
        let mut line = 0;
        let mut guided = |mut item: MenuItem| {
            let at = line;
            line += 1;
            let Some(guide) = &self.guide else {
                return item.into_any_element();
            };
            let off = item.held.disabled;
            item.active = Some(guide.active == Some(at) && !off);
            item.place = Some(place.clone());
            let moved = guide.moved.clone();
            div()
                .id(("line", at))
                .on_mouse_move(move |_, window, cx| {
                    if !off {
                        moved(at, window, cx);
                    }
                })
                .child(item)
                .into_any_element()
        };
        let groups: Vec<_> = self
            .groups
            .into_iter()
            .enumerate()
            .map(|(i, (title, items))| {
                let items: Vec<_> = items.into_iter().map(&mut guided).collect();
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
            })
            .collect();
        // The room is taken whole at once, so nothing around it moves.
        div()
            .id(self.id)
            .role(Role::Menu)
            .flex_none()
            .w(whole.width)
            .h(whole.height)
            .child(
                div()
                    .w(now.width)
                    .h(now.height)
                    .overflow_hidden()
                    .opacity((open * motion::SEEN_BY.recip()).min(1.))
                    .bg(look.tone.overlay)
                    .shadow(look.shadow(Depth::Overlay))
                    .lit(radius::CARD, look.edge(Relief::Raised, Reach::Panel))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .w(whole.width)
                            .p(size::MENU_PAD)
                            .opacity(arrival(open, motion::ROWS_FROM))
                            .children(slip)
                            .children(groups),
                    ),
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
