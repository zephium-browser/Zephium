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
        .bg(p.surface.overlay)
        .border_1()
        .border_color(if look.is_dark() {
            p.control.border
        } else {
            p.separator
        })
        .shadow(look.depth(Elevation::Popover))
        .text_color(p.text.primary)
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::parts::menu::width::{fit, Row};
        use crate::tokens::Step;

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
        let any_icon = self
            .items
            .iter()
            .any(|i| matches!(i, MenuItem::Action { icon: Some(_), .. }));
        let row_radius = radius::inset_radius(radius::PANEL, size::MENU_CHROME);
        let padding = (window.pixel_snap(crate::look::line::EDGE)
            + window.pixel_snap(size::MENU_CHROME)
            + window.pixel_snap(space::S8))
            * 2.;
        let gap = window.pixel_snap(space::S6);
        let mut fixed = padding;
        if any_checked {
            fixed += window.pixel_snap(space::S12) + gap;
        }
        if any_icon {
            fixed += window.pixel_snap(size::ICON) + gap;
        }
        let body = Step {
            size: text::BODY.size,
            line: text::BODY.line,
            weight: window.text_style().font_weight.0,
        };
        let header = Step {
            size: text::SUBHEAD.size,
            line: text::SUBHEAD.line,
            weight: gpui::FontWeight::SEMIBOLD.0,
        };
        let rows = self.items.iter().filter_map(|item| match item {
            MenuItem::Separator => None,
            MenuItem::Header(label) => Some(Row::new(label, header, padding)),
            MenuItem::Action {
                label, shortcut, ..
            } => {
                let mut row = Row::new(label, body, fixed);
                if let Some(keys) = shortcut {
                    row.fixed += gap;
                    row.end = Some((keys, body));
                }
                Some(row)
            }
        });
        let width = fit(&self.id, self.width, rows, window);
        let on = p.text.on_accent;
        panel(cx)
            .id(self.id)
            .role(Role::Menu)
            .aria_label(self.label)
            .w(width)
            .rounded(radius::PANEL)
            .p(size::MENU_CHROME)
            .flex()
            .flex_col()
            .children(self.items.into_iter().enumerate().map(|(ix, item)| {
                match item {
                    MenuItem::Separator => div()
                        .h(size::MENU_SEPARATOR)
                        .px(space::S8)
                        .flex()
                        .items_center()
                        .child(div().w_full().h(px(1.)).bg(p.separator))
                        .into_any_element(),
                    MenuItem::Header(label) => div()
                        .h(size::MENU_ROW)
                        .px(space::S8)
                        .flex()
                        .items_center()
                        .text_step(text::SUBHEAD)
                        .semibold()
                        .text_color(p.text.tertiary)
                        .one_line()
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
                        let group: SharedString = format!("menu-row-{ix}").into();
                        let fg = if danger {
                            p.status.danger
                        } else {
                            p.text.primary
                        };
                        let fill = if danger {
                            p.status.danger
                        } else {
                            p.selection.active
                        };
                        let lit = highlighted && !disabled;
                        let (fg, icon_fg, keys_fg) = if lit {
                            (on, on, on.opacity(0.75))
                        } else {
                            (
                                fg,
                                if danger {
                                    p.status.danger
                                } else {
                                    p.text.secondary
                                },
                                p.text.tertiary,
                            )
                        };
                        let hover_group = (!disabled).then(|| group.clone());
                        let tint = |icon: Icon| match &hover_group {
                            Some(g) => icon.group_color(g.clone(), on),
                            None => icon,
                        };
                        div()
                            .id(("menu-item", ix))
                            .group(group.clone())
                            .role(if checked.is_some() {
                                Role::MenuItemCheckBox
                            } else {
                                Role::MenuItem
                            })
                            .aria_label(label.clone())
                            .when_some(checked, |el, c| {
                                el.aria_toggled(if c { Toggled::True } else { Toggled::False })
                            })
                            .h(size::MENU_ROW)
                            .px(space::S8)
                            .gap(space::S6)
                            .flex()
                            .items_center()
                            .rounded(row_radius)
                            .text_step(text::BODY)
                            .text_color(fg)
                            .when(lit, |el| el.bg(fill))
                            .when(disabled, |el| {
                                el.text_color(p.text.tertiary).aria_disabled(true)
                            })
                            .when(!disabled, |el| el.hover(move |s| s.bg(fill).text_color(on)))
                            .when(any_checked, |el| {
                                el.child(div().w(space::S12).flex_none().when(
                                    checked == Some(true),
                                    |el| {
                                        el.child(tint(
                                            Icon::new(IconName::Tick).size(px(12.)).color(fg),
                                        ))
                                    },
                                ))
                            })
                            .when(any_icon, |el| {
                                el.child(div().size(size::ICON).flex_none().when_some(
                                    icon,
                                    |el, icon| {
                                        el.child(tint(
                                            Icon::new(icon).size(size::ICON).color(icon_fg),
                                        ))
                                    },
                                ))
                            })
                            .child(div().flex_1().one_line().child(label))
                            .when_some(shortcut, |el, keys| {
                                let mut keys_el = div().text_color(keys_fg).child(keys);
                                if let Some(g) = hover_group.clone() {
                                    keys_el = keys_el
                                        .group_hover(g, move |s| s.text_color(on.opacity(0.75)));
                                }
                                el.child(keys_el)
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
            .rounded(radius::WINDOW)
            .p(space::S16)
            .flex()
            .flex_col()
            .gap(space::S12)
            .when_some(self.title, |el, title| {
                el.child(
                    div()
                        .text_step(text::BODY)
                        .semibold()
                        .text_color(p.text.primary)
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
        // A help tag: a small plate on the overlay surface, never a panel.
        let (bg, fg, faint) = (p.surface.overlay, p.text.primary, p.text.secondary);
        div()
            .flex()
            .items_center()
            .gap(space::S6)
            .h(size::CONTROL)
            .px(space::S8)
            .rounded(radius::CONTROL)
            .bg(bg)
            .border_1()
            .border_color(if look.is_dark() {
                p.control.border
            } else {
                p.separator
            })
            .shadow(look.depth(Elevation::Popover))
            .ui_font()
            .text_step(text::CALLOUT)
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
            .rounded(radius::WINDOW)
            .bg(p.surface.overlay)
            .border_1()
            .border_color(if look.is_dark() {
                p.control.border
            } else {
                p.separator
            })
            .shadow(look.depth(Elevation::Sheet))
            .ui_font()
            .p(space::S20)
            .flex()
            .flex_col()
            .when_some(self.icon, |el, (icon, warning)| {
                el.child(
                    div()
                        .size(px(40.))
                        .mb(space::S16)
                        .rounded(radius::PANEL)
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(if warning {
                            p.status.danger_tint
                        } else {
                            p.control.fill
                        })
                        .child(Icon::new(icon).size(size::ICON_LARGE).color(if warning {
                            p.status.danger
                        } else {
                            p.text.secondary
                        })),
                )
            })
            .child(
                div()
                    .text_step(text::TITLE3)
                    .semibold()
                    .text_color(p.text.primary)
                    .child(self.title),
            )
            .child(
                div()
                    .mt(space::S6)
                    .text_step(text::BODY)
                    .text_color(p.text.secondary)
                    .child(self.body),
            )
            .when(!self.children.is_empty(), |el| {
                el.child(
                    div()
                        .mt(space::S16)
                        .flex()
                        .flex_col()
                        .gap(space::S8)
                        .children(self.children),
                )
            })
            .child(
                div()
                    .mt(space::S20)
                    .flex()
                    .justify_end()
                    .gap(space::S8)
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
