//! The sidebar: where am I, and what is here.
//!
//! The pieces ([`SideRow`], [`app_tile`], [`space_title`], [`section_title`])
//! return plain elements an owner can extend with drag, drop and menus;
//! [`Sidebar`] composes them from a [`SidebarModel`].

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement,
    Pixels, RenderOnce, Role, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};

use crate::activity::{AgentState, StateMark};
use crate::button::{Button, ButtonSize, Handler, ValueHandler};
use crate::icon::{Glyph, Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Elevation, Look, Palette};
use crate::style::TextStyled;

/// Height of one sidebar row.
pub const ROW: Pixels = size::SIDEBAR_ROW;
/// Side of an app tile.
pub const TILE: Pixels = px(28.);

/// How a row relates to where you are. Only one row is ever `Selected`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    /// You are inside this, but something within it holds the selection.
    Here,
    Selected,
}

/// One row: an optional glyph or fold mark, a title, an optional trailing part.
pub struct SideRow {
    id: ElementId,
    title: SharedString,
    glyph: Option<Glyph>,
    fold: Option<bool>,
    mark: Mark,
    indent: Pixels,
    editor: Option<AnyElement>,
    role: Role,
}

impl SideRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            glyph: None,
            fold: None,
            mark: Mark::None,
            indent: px(0.),
            editor: None,
            role: Role::TreeItem,
        }
    }
    pub fn glyph(mut self, glyph: impl Into<Glyph>) -> Self {
        self.glyph = Some(glyph.into());
        self
    }
    /// A row that folds, open or closed. It shows the fold mark instead of a glyph.
    pub fn fold(mut self, expanded: bool) -> Self {
        self.fold = Some(expanded);
        self
    }
    pub fn mark(mut self, mark: Mark) -> Self {
        self.mark = mark;
        self
    }
    pub fn indent(mut self, indent: Pixels) -> Self {
        self.indent = indent;
        self
    }
    /// Replaces the title with an editor while the row is renamed.
    pub fn editor(mut self, editor: Option<AnyElement>) -> Self {
        self.editor = editor;
        self
    }
    pub fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }

    /// The row as an element; add trailing children, handlers, drag and menus to it.
    pub fn build(self, look: &Look) -> Stateful<Div> {
        let p = look.palette;
        let selected = self.mark == Mark::Selected;
        let strong = self.mark != Mark::None;
        let glyph_color = if selected {
            p.text.primary
        } else {
            p.text.secondary
        };
        let lead = if let Some(expanded) = self.fold {
            Some(
                div()
                    .size(size::ICON)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(if expanded {
                            IconName::ArrowDown
                        } else {
                            IconName::ArrowRight
                        })
                        .size(size::ICON_SMALL - px(2.))
                        .color(p.text.tertiary),
                    )
                    .into_any_element(),
            )
        } else {
            self.glyph.map(|g| g.render(size::ICON, glyph_color))
        };
        // Selection is a quiet fill that reads on the material and on the
        // opaque sidebar alike; no raised card inside a list.
        let fill = if look.is_dark() {
            gpui::white().opacity(0.1)
        } else {
            p.text.primary.opacity(0.075)
        };
        div()
            .id(self.id)
            .role(self.role)
            .aria_label(self.title.clone())
            .aria_selected(selected)
            .when_some(self.fold, |el, open| el.aria_expanded(open))
            .flex()
            .flex_none()
            .items_center()
            .gap(space::S8)
            .h(ROW)
            .pl(space::S8 + self.indent)
            .pr(space::S6)
            .rounded(radius::CONTROL + px(1.))
            .text_step(text::BODY)
            .text_color(p.text.primary)
            .cursor_pointer()
            .map(|el| {
                if selected {
                    el.bg(fill).medium()
                } else {
                    let hover = p.control.fill;
                    el.when(strong, |el| el.medium())
                        .hover(move |s| s.bg(hover).text_color(p.text.primary))
                }
            })
            .active(move |s| s.bg(p.control.pressed))
            .children(lead)
            .child(match self.editor {
                Some(editor) => div().flex_1().min_w_0().child(editor),
                None => div().flex_1().min_w_0().one_line().child(self.title),
            })
    }
}

/// A square tile for an app: the site's own icon on a small raised plate.
pub fn app_tile(
    id: impl Into<ElementId>,
    name: SharedString,
    glyph: Glyph,
    look: &Look,
) -> Stateful<Div> {
    let p = look.palette;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name.clone())
        .tooltip(crate::overlay::Tooltip::view(name, None))
        .relative()
        .size(TILE)
        .flex_none()
        .rounded(radius::BUTTON)
        .bg(if look.is_dark() {
            p.surface.content
        } else {
            p.surface.overlay
        })
        .shadow(look.depth(Elevation::Flat))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(p.control.fill))
        .child(glyph.render(px(16.), p.text.primary))
}

/// The name of the current space, with the mark that says it switches.
pub fn space_title(id: impl Into<ElementId>, name: SharedString, look: &Look) -> Stateful<Div> {
    let p = look.palette;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(format!("Space: {name}. Switch space"))
        .h(px(28.))
        .px(space::S8)
        .flex()
        .items_center()
        .gap(space::S4)
        .rounded(radius::CONTROL + px(1.))
        .cursor_pointer()
        .hover(move |s| s.bg(p.control.fill))
        .child(
            div()
                .text_step(text::CALLOUT)
                .semibold()
                .text_color(p.text.primary)
                .one_line()
                .child(name),
        )
        .child(
            Icon::new(IconName::ArrowDown)
                .size(px(11.))
                .color(p.text.tertiary),
        )
}

pub fn section_title(title: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .px(space::S8)
        .h(size::SIDEBAR_ROW - px(2.))
        .flex()
        .items_center()
        .text_step(text::CALLOUT)
        .medium()
        .text_color(p.text.tertiary)
        .child(title.into())
}

/// A quiet count at the end of a row.
pub fn row_count(n: usize, p: &Palette) -> Div {
    div()
        .flex_none()
        .text_step(text::CALLOUT)
        .text_color(p.text.tertiary)
        .child(n.to_string())
}

#[derive(Clone)]
pub struct SidebarApp {
    pub name: SharedString,
    pub icon: Glyph,
    /// Something new inside since you last looked.
    pub unread: bool,
}

#[derive(Clone)]
pub struct SidebarWorkspace {
    pub name: SharedString,
    pub icon: Glyph,
    pub selected: bool,
    pub state: Option<AgentState>,
}

#[derive(Clone)]
pub struct OutlineItem {
    pub icon: Glyph,
    pub title: SharedString,
    pub state: Option<AgentState>,
    pub selected: bool,
}

#[derive(Clone)]
pub struct OutlineGroup {
    pub icon: Glyph,
    pub title: SharedString,
    pub expanded: bool,
    pub state: Option<AgentState>,
    pub items: Vec<OutlineItem>,
}

/// Everything the sidebar shows. Plain values; the owner fills them.
#[derive(Clone)]
pub struct SidebarModel {
    pub apps: Vec<SidebarApp>,
    pub space: SharedString,
    pub workspaces: Vec<SidebarWorkspace>,
    pub outline_title: SharedString,
    pub outline: Vec<OutlineGroup>,
}

#[derive(Default, Clone)]
pub struct SidebarActions {
    pub on_app: Option<ValueHandler<usize>>,
    pub on_space: Option<Handler>,
    pub on_workspace: Option<ValueHandler<usize>>,
    pub on_new_workspace: Option<Handler>,
    pub on_group: Option<ValueHandler<usize>>,
    pub on_item: Option<ValueHandler<(usize, usize)>>,
    pub on_hide: Option<Handler>,
}

#[derive(IntoElement)]
pub struct Sidebar {
    model: SidebarModel,
    actions: SidebarActions,
    width: Pixels,
    /// Room left at the top for the window's own controls (macOS).
    top_inset: Pixels,
}

impl Sidebar {
    pub fn new(model: SidebarModel, actions: SidebarActions) -> Self {
        Self {
            model,
            actions,
            width: size::SIDEBAR,
            top_inset: px(44.),
        }
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
    pub fn top_inset(mut self, inset: Pixels) -> Self {
        self.top_inset = inset;
        self
    }
}

impl RenderOnce for Sidebar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let m = self.model;
        let a = self.actions;
        let item_selected = m.outline.iter().any(|g| g.items.iter().any(|i| i.selected));

        let apps = div()
            .id("sidebar-apps")
            .role(Role::Toolbar)
            .aria_label("Apps")
            .px(space::S12)
            .flex()
            .flex_wrap()
            .gap(space::S6)
            .children(m.apps.into_iter().enumerate().map(|(i, app)| {
                let h = a.on_app.clone();
                app_tile(("app", i), app.name, app.icon, &look)
                    .when(app.unread, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top(px(-2.))
                                .right(px(-2.))
                                .size(px(8.))
                                .rounded(radius::CAPSULE)
                                .bg(p.accent)
                                .border_2()
                                .border_color(p.surface.chrome),
                        )
                    })
                    .when_some(h, |el, h| el.on_click(move |_, w, cx| h(i, w, cx)))
            }));

        let workspaces = div()
            .id("workspaces")
            .role(Role::Tree)
            .aria_label("Workspaces")
            .px(space::S6)
            .flex()
            .flex_col()
            .gap(px(1.))
            .children(m.workspaces.into_iter().enumerate().map(|(i, ws)| {
                let h = a.on_workspace.clone();
                let mark = match (ws.selected, item_selected) {
                    (true, true) => Mark::Here,
                    (true, false) => Mark::Selected,
                    _ => Mark::None,
                };
                SideRow::new(("workspace", i), ws.name)
                    .glyph(ws.icon)
                    .mark(mark)
                    .build(&look)
                    .when_some(ws.state, |el, s| el.child(StateMark::new(s).size(px(12.))))
                    .when_some(h, |el, h| el.on_click(move |_, w, cx| h(i, w, cx)))
            }));

        let mut rows: Vec<AnyElement> = Vec::new();
        for (gi, group) in m.outline.into_iter().enumerate() {
            if group.items.len() <= 1 {
                let item = group.items.into_iter().next();
                let selected = item.as_ref().is_some_and(|i| i.selected);
                let title = item
                    .as_ref()
                    .map_or(group.title.clone(), |i| i.title.clone());
                let icon = item.map_or(group.icon, |i| i.icon);
                let h = a.on_item.clone();
                rows.push(
                    SideRow::new(("outline-item", gi * 1000), title)
                        .glyph(icon)
                        .mark(if selected { Mark::Selected } else { Mark::None })
                        .build(&look)
                        .when_some(group.state, |el, s| {
                            el.child(StateMark::new(s).size(px(12.)))
                        })
                        .when_some(h, |el, h| el.on_click(move |_, w, cx| h((gi, 0), w, cx)))
                        .into_any_element(),
                );
                continue;
            }
            let n = group.items.len();
            let h = a.on_group.clone();
            rows.push(
                SideRow::new(("outline-group", gi), group.title)
                    .fold(group.expanded)
                    .build(&look)
                    .aria_level(1)
                    .child(match group.state {
                        Some(s) => StateMark::new(s).size(px(12.)).into_any_element(),
                        None => row_count(n, &p).into_any_element(),
                    })
                    .when_some(h, |el, h| el.on_click(move |_, w, cx| h(gi, w, cx)))
                    .into_any_element(),
            );
            if group.expanded {
                for (ii, item) in group.items.into_iter().enumerate() {
                    let h = a.on_item.clone();
                    rows.push(
                        SideRow::new(("outline-item", gi * 1000 + ii + 1), item.title)
                            .glyph(item.icon)
                            .indent(px(18.))
                            .mark(if item.selected {
                                Mark::Selected
                            } else {
                                Mark::None
                            })
                            .build(&look)
                            .aria_level(2)
                            .when_some(item.state, |el, s| {
                                el.child(StateMark::new(s).size(px(12.)))
                            })
                            .when_some(h, |el, h| el.on_click(move |_, w, cx| h((gi, ii), w, cx)))
                            .into_any_element(),
                    );
                }
            }
        }
        let outline = div()
            .id("outline")
            .role(Role::Tree)
            .aria_label(m.outline_title.clone())
            .px(space::S6)
            .flex()
            .flex_col()
            .gap(px(1.))
            .children(rows);

        let mut hide = Button::icon("sidebar-hide", IconName::Sidebar, "Hide sidebar")
            .size(ButtonSize::Regular);
        if let Some(h) = a.on_hide.clone() {
            hide = hide.on_click(move |w, cx| h(w, cx));
        }
        let mut add =
            Button::icon("workspace-new", IconName::Add, "New workspace").size(ButtonSize::Regular);
        if let Some(h) = a.on_new_workspace.clone() {
            add = add.on_click(move |w, cx| h(w, cx));
        }
        let mut space = space_title("space-switch", m.space, &look);
        if let Some(h) = a.on_space.clone() {
            space = space.on_click(move |_, w, cx| h(w, cx));
        }

        div()
            .id("sidebar")
            .role(Role::Navigation)
            .aria_label("Sidebar")
            .w(self.width)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(p.surface.chrome)
            .border_r_1()
            .border_color(p.separator)
            .ui_font()
            .child(
                div()
                    .h(self.top_inset)
                    .flex()
                    .items_center()
                    .justify_end()
                    .px(space::S8)
                    .child(hide),
            )
            .child(apps)
            .child(
                div()
                    .mt(space::S16)
                    .flex()
                    .items_center()
                    .px(space::S6)
                    .child(div().flex_1().min_w_0().child(space))
                    .child(add),
            )
            .child(div().mt(space::S2).child(workspaces))
            .child(div().mx(space::S16).my(space::S8).h(px(1.)).bg(p.separator))
            .child(
                div()
                    .px(space::S6)
                    .child(section_title(m.outline_title, &p)),
            )
            .child(div().flex_1().min_h_0().overflow_hidden().child(outline))
    }
}
