use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::button::Handler;
use crate::icon::{Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Elevation};
use crate::style::TextStyled;

/// A leading mark for a row: an icon on a tinted tile.
#[derive(IntoElement)]
pub struct Tile {
    icon: IconName,
    tint: Option<Hsla>,
    size: gpui::Pixels,
}

impl Tile {
    pub fn new(icon: IconName) -> Self {
        Self {
            icon,
            tint: None,
            size: px(28.),
        }
    }
    /// Colours the tile; use only where the colour means something.
    pub fn tint(mut self, tint: Hsla) -> Self {
        self.tint = Some(tint);
        self
    }
    pub fn size(mut self, size: gpui::Pixels) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Tile {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let (bg, fg) = match self.tint {
            Some(t) => (t.opacity(0.14), t),
            None => (p.control.fill, p.text.secondary),
        };
        div()
            .flex_none()
            .size(self.size)
            .rounded(self.size * 0.3)
            .bg(bg)
            .when(self.tint.is_none(), |el| {
                el.border_1().border_color(p.separator)
            })
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(self.icon).size(self.size * 0.55).color(fg))
    }
}

/// A row in a list.
#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    leading: Option<AnyElement>,
    title: SharedString,
    detail: Option<SharedString>,
    trailing: Option<AnyElement>,
    selected: bool,
    chevron: bool,
    on_click: Option<Handler>,
}

impl ListRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            leading: None,
            title: title.into(),
            detail: None,
            trailing: None,
            selected: false,
            chevron: false,
            on_click: None,
        }
    }
    pub fn leading(mut self, el: impl IntoElement) -> Self {
        self.leading = Some(el.into_any_element());
        self
    }
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    pub fn trailing(mut self, el: impl IntoElement) -> Self {
        self.trailing = Some(el.into_any_element());
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Shows that the row leads somewhere.
    pub fn chevron(mut self) -> Self {
        self.chevron = true;
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ListRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.title.clone())
            .aria_selected(self.selected)
            .flex()
            .items_center()
            .gap(space::S12)
            .min_h(px(44.))
            .px(space::S12)
            .py(space::S6)
            .rounded(radius::BUTTON)
            .when(self.selected, |el| el.bg(p.selection.inactive))
            .when(self.on_click.is_some(), |el| {
                el.cursor_pointer().hover(move |s| s.bg(p.control.fill))
            })
            .children(self.leading)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_step(text::BODY)
                            .text_color(p.text.primary)
                            .one_line()
                            .child(self.title),
                    )
                    .when_some(self.detail, |el, d| {
                        el.child(
                            div()
                                .text_step(text::CALLOUT)
                                .text_color(p.text.tertiary)
                                .one_line()
                                .child(d),
                        )
                    }),
            )
            .children(self.trailing)
            .when(self.chevron, |el| {
                el.child(
                    Icon::new(IconName::ArrowRight)
                        .size(size::ICON_SMALL)
                        .color(p.text.tertiary),
                )
            })
            .when_some(self.on_click, |el, h| el.on_click(move |_, w, cx| h(w, cx)))
    }
}

/// Rows grouped on one inset surface, with an optional heading and footnote.
#[derive(IntoElement)]
pub struct InsetGroup {
    title: Option<SharedString>,
    footnote: Option<SharedString>,
    rows: Vec<AnyElement>,
}

impl InsetGroup {
    pub fn new() -> Self {
        Self {
            title: None,
            footnote: None,
            rows: Vec::new(),
        }
    }
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }
    pub fn footnote(mut self, note: impl Into<SharedString>) -> Self {
        self.footnote = Some(note.into());
        self
    }
    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }
}

impl Default for InsetGroup {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for InsetGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let count = self.rows.len();
        div()
            .id("inset-group")
            .role(Role::List)
            .flex()
            .flex_col()
            .gap(space::S6)
            .when_some(self.title, |el, t| {
                el.child(
                    div()
                        .px(space::S12)
                        .text_step(text::CALLOUT)
                        .medium()
                        .text_color(p.text.secondary)
                        .child(t),
                )
            })
            .child(
                div()
                    .rounded(radius::PANEL)
                    .bg(p.surface.content)
                    .border_1()
                    .border_color(p.separator)
                    .shadow(look.depth(Elevation::Flat))
                    .p(space::S4)
                    .flex()
                    .flex_col()
                    .children(self.rows.into_iter().enumerate().flat_map(|(i, row)| {
                        let sep = (i + 1 < count).then(|| {
                            div()
                                .h(px(1.))
                                .ml(px(49.))
                                .mr(space::S12)
                                .bg(p.separator)
                                .into_any_element()
                        });
                        std::iter::once(row).chain(sep)
                    })),
            )
            .when_some(self.footnote, |el, t| {
                el.child(
                    div()
                        .px(space::S12)
                        .text_step(text::CALLOUT)
                        .text_color(p.text.tertiary)
                        .child(t),
                )
            })
    }
}
