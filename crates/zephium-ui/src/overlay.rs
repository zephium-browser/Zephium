//! Panels that float above everything: menus, popovers, tooltips, dialogs.
//! They draw the panel; the owner decides where and when it shows (for
//! example inside `deferred(anchored())`) and closes it.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, AppContext as _, ElementId, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    Toggled, Window,
};

use crate::button::{Button, ButtonKind, Handler};
use crate::icon::{Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Elevation};
use crate::style::TextStyled;

/// The shared body of every floating panel: raised tone, fine light edge, soft shadow.
pub fn panel(cx: &App) -> gpui::Div {
    let look = cx.look();
    let p = look.palette;
    div()
        .bg(p.raised)
        .border_1()
        .border_color(if look.is_dark() {
            p.line_strong
        } else {
            p.line
        })
        .shadow(look.depth(Elevation::Float))
        .text_color(p.ink)
        .ui_font()
}

pub enum MenuItem {
    Action {
        label: SharedString,
        icon: Option<IconName>,
        shortcut: Option<SharedString>,
        checked: Option<bool>,
        danger: bool,
        disabled: bool,
        highlighted: bool,
        on_select: Option<Handler>,
    },
    Header(SharedString),
    Separator,
}

impl MenuItem {
    pub fn action(label: impl Into<SharedString>) -> Self {
        Self::Action {
            label: label.into(),
            icon: None,
            shortcut: None,
            checked: None,
            danger: false,
            disabled: false,
            highlighted: false,
            on_select: None,
        }
    }
    pub fn header(label: impl Into<SharedString>) -> Self {
        Self::Header(label.into())
    }
    pub fn icon(mut self, name: IconName) -> Self {
        if let Self::Action { icon, .. } = &mut self {
            *icon = Some(name);
        }
        self
    }
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        if let Self::Action { shortcut, .. } = &mut self {
            *shortcut = Some(keys.into());
        }
        self
    }
    pub fn checked(mut self, value: bool) -> Self {
        if let Self::Action { checked, .. } = &mut self {
            *checked = Some(value);
        }
        self
    }
    pub fn danger(mut self) -> Self {
        if let Self::Action { danger, .. } = &mut self {
            *danger = true;
        }
        self
    }
    pub fn disabled(mut self) -> Self {
        if let Self::Action { disabled, .. } = &mut self {
            *disabled = true;
        }
        self
    }
    /// The row the keyboard or pointer is on.
    pub fn highlighted(mut self) -> Self {
        if let Self::Action { highlighted, .. } = &mut self {
            *highlighted = true;
        }
        self
    }
    pub fn on_select(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        if let Self::Action { on_select, .. } = &mut self {
            *on_select = Some(Rc::new(handler));
        }
        self
    }
}

/// A menu panel.
#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    label: SharedString,
    items: Vec<MenuItem>,
    width: Pixels,
}

impl Menu {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        items: Vec<MenuItem>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            items,
            width: px(232.),
        }
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
}

impl RenderOnce for Menu {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let any_checked = self.items.iter().any(|i| {
            matches!(
                i,
                MenuItem::Action {
                    checked: Some(_),
                    ..
                }
            )
        });
        panel(cx)
            .id(self.id)
            .role(Role::Menu)
            .aria_label(self.label)
            .w(self.width)
            .rounded(radius::LG)
            .p(space::S2)
            .flex()
            .flex_col()
            .children(self.items.into_iter().enumerate().map(|(ix, item)| {
                match item {
                    MenuItem::Separator => div()
                        .my(space::S2)
                        .mx(space::S4)
                        .h(px(1.))
                        .bg(p.line)
                        .into_any_element(),
                    MenuItem::Header(label) => div()
                        .px(space::S4)
                        .pt(space::S4)
                        .pb(space::S2)
                        .text_step(text::MICRO)
                        .medium()
                        .text_color(p.ink_faint)
                        .child(label)
                        .into_any_element(),
                    MenuItem::Action {
                        label,
                        icon,
                        shortcut,
                        checked,
                        danger,
                        disabled,
                        highlighted,
                        on_select,
                    } => {
                        let fg = if danger { p.danger } else { p.ink };
                        div()
                            .id(("menu-item", ix))
                            .role(if checked.is_some() {
                                Role::MenuItemCheckBox
                            } else {
                                Role::MenuItem
                            })
                            .aria_label(label.clone())
                            .when_some(checked, |el, c| {
                                el.aria_toggled(if c { Toggled::True } else { Toggled::False })
                            })
                            .h(px(30.))
                            .px(space::S4)
                            .gap(space::S4)
                            .flex()
                            .items_center()
                            .rounded(radius::MD)
                            .text_step(text::UI)
                            .text_color(fg)
                            .when(highlighted, |el| {
                                el.bg(if danger { p.danger_soft } else { p.selected })
                            })
                            .when(disabled, |el| el.opacity(0.4).aria_disabled(true))
                            .when(!disabled, |el| {
                                el.cursor_pointer().hover(move |s| {
                                    s.bg(if danger { p.danger_soft } else { p.hover })
                                })
                            })
                            .when(any_checked, |el| {
                                el.child(div().w(px(14.)).flex_none().when(
                                    checked == Some(true),
                                    |el| {
                                        el.child(
                                            Icon::new(IconName::Tick).size(px(14.)).color(p.ink),
                                        )
                                    },
                                ))
                            })
                            .when_some(icon, |el, icon| {
                                el.child(Icon::new(icon).size(size::ICON).color(if danger {
                                    p.danger
                                } else {
                                    p.ink_soft
                                }))
                            })
                            .child(div().flex_1().one_line().child(label))
                            .when_some(shortcut, |el, keys| {
                                el.child(
                                    div()
                                        .text_step(text::SMALL)
                                        .text_color(p.ink_faint)
                                        .child(keys),
                                )
                            })
                            .when_some(on_select.filter(|_| !disabled), |el, handler| {
                                el.on_click(move |_, window, cx| handler(window, cx))
                            })
                            .into_any_element()
                    }
                }
            }))
    }
}

/// A popover: a raised panel with free content and an optional title.
#[derive(IntoElement)]
pub struct Popover {
    id: ElementId,
    title: Option<SharedString>,
    width: Pixels,
    children: Vec<AnyElement>,
}

impl Popover {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            title: None,
            width: px(300.),
            children: Vec::new(),
        }
    }
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
}

impl ParentElement for Popover {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Popover {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        panel(cx)
            .id(self.id)
            .role(Role::Dialog)
            .when_some(self.title.clone(), |el, t| el.aria_label(t))
            .w(self.width)
            .rounded(radius::XL)
            .p(space::S6)
            .flex()
            .flex_col()
            .gap(space::S5)
            .when_some(self.title, |el, title| {
                el.child(
                    div()
                        .text_step(text::UI)
                        .semibold()
                        .text_color(p.ink)
                        .child(title),
                )
            })
            .children(self.children)
    }
}

/// A tooltip: a short name and, optionally, its keys.
#[derive(IntoElement)]
pub struct Tooltip {
    label: SharedString,
    keys: Option<SharedString>,
}

impl Tooltip {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            keys: None,
        }
    }
    pub fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.keys = Some(keys.into());
        self
    }
    /// For `.tooltip(...)` on any interactive element.
    pub fn view(
        label: impl Into<SharedString>,
        keys: Option<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
        let label = label.into();
        move |_, cx| {
            let label = label.clone();
            let keys = keys.clone();
            cx.new(|_| TooltipView { label, keys }).into()
        }
    }
}

struct TooltipView {
    label: SharedString,
    keys: Option<SharedString>,
}

impl gpui::Render for TooltipView {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        Tooltip {
            label: self.label.clone(),
            keys: self.keys.clone(),
        }
    }
}

impl RenderOnce for Tooltip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        // A small dark whisper in both appearances, never a full panel.
        let (bg, fg, faint) = if look.is_dark() {
            (p.raised.blend(p.hover), p.ink, p.ink_soft)
        } else {
            (p.solid, p.on_solid, p.on_solid.opacity(0.6))
        };
        div()
            .flex()
            .items_center()
            .gap(space::S3)
            .h(size::CONTROL_SM)
            .px(space::S4)
            .rounded(radius::SM)
            .bg(bg)
            .when(look.is_dark(), |el| {
                el.border_1().border_color(p.line_strong)
            })
            .shadow(look.depth(Elevation::Float))
            .ui_font()
            .text_step(text::SMALL)
            .medium()
            .text_color(fg)
            .child(self.label)
            .when_some(self.keys, |el, keys| {
                el.child(div().text_color(faint).child(keys))
            })
    }
}

/// A dialog's action button.
pub struct DialogAction {
    pub label: SharedString,
    pub kind: ButtonKind,
    pub on_click: Option<Handler>,
}

impl DialogAction {
    pub fn new(label: impl Into<SharedString>, kind: ButtonKind) -> Self {
        Self {
            label: label.into(),
            kind,
            on_click: None,
        }
    }
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

/// A dialog: an icon, a title, what will happen, and the choice.
#[derive(IntoElement)]
pub struct Dialog {
    id: ElementId,
    icon: Option<(IconName, bool)>,
    title: SharedString,
    body: SharedString,
    actions: Vec<DialogAction>,
    children: Vec<AnyElement>,
    width: Pixels,
}

impl Dialog {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            icon: None,
            title: title.into(),
            body: body.into(),
            actions: Vec::new(),
            children: Vec::new(),
            width: px(400.),
        }
    }
    /// An icon above the title; `warning` tints it for irreversible actions.
    pub fn icon(mut self, icon: IconName, warning: bool) -> Self {
        self.icon = Some((icon, warning));
        self
    }
    pub fn action(mut self, action: DialogAction) -> Self {
        self.actions.push(action);
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
}

impl ParentElement for Dialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Dialog {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        div()
            .id(self.id)
            .role(Role::AlertDialog)
            .aria_label(self.title.clone())
            .aria_description(self.body.clone())
            .w(self.width)
            .rounded(px(20.))
            .bg(p.raised)
            .border_1()
            .border_color(if look.is_dark() {
                p.line_strong
            } else {
                p.line
            })
            .shadow(look.depth(Elevation::Modal))
            .ui_font()
            .p(space::S8)
            .flex()
            .flex_col()
            .when_some(self.icon, |el, (icon, warning)| {
                el.child(
                    div()
                        .size(px(40.))
                        .mb(space::S6)
                        .rounded(radius::LG)
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(if warning { p.danger_soft } else { p.sunken })
                        .child(Icon::new(icon).size(size::ICON_LG).color(if warning {
                            p.danger
                        } else {
                            p.ink_soft
                        })),
                )
            })
            .child(
                div()
                    .text_step(text::LEAD)
                    .semibold()
                    .text_color(p.ink)
                    .child(self.title),
            )
            .child(
                div()
                    .mt(space::S3)
                    .text_step(text::UI)
                    .text_color(p.ink_soft)
                    .child(self.body),
            )
            .when(!self.children.is_empty(), |el| {
                el.child(
                    div()
                        .mt(space::S6)
                        .flex()
                        .flex_col()
                        .gap(space::S4)
                        .children(self.children),
                )
            })
            .child(
                div()
                    .mt(space::S8)
                    .flex()
                    .justify_end()
                    .gap(space::S4)
                    .children(self.actions.into_iter().enumerate().map(|(i, action)| {
                        let mut b =
                            Button::new(("dialog-action", i), action.label).kind(action.kind);
                        if let Some(h) = action.on_click {
                            b = b.on_click(move |w, cx| h(w, cx));
                        }
                        b
                    })),
            )
    }
}

/// Dims what is behind a dialog. Tone only, no blur.
pub fn scrim(cx: &App) -> gpui::Div {
    div().absolute().inset_0().bg(cx.look().palette.scrim)
}
