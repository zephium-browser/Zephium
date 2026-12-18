//! The canvas ground, placed cards and the lines between them, and the
//! minimal top of an open card.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, point, px, size, AnyElement, App, Bounds, InteractiveElement, IntoElement,
    ParentElement, PathBuilder, Pixels, Point, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use crate::button::{Button, ButtonSize, Handler};
use crate::icon::{Icon, IconName};
use crate::look::{radius, space, text, ActiveLook};
use crate::style::TextStyled;

/// The workspace ground: a quiet tone and a regular grid of fine dots that
/// moves with the canvas.
#[derive(IntoElement)]
pub struct Ground {
    spacing: Pixels,
    offset: Point<Pixels>,
    items: Vec<(Point<Pixels>, AnyElement)>,
    links: Vec<(Point<Pixels>, Point<Pixels>, bool)>,
}

impl Ground {
    pub fn new() -> Self {
        Self {
            spacing: px(22.),
            offset: point(px(0.), px(0.)),
            items: Vec::new(),
            links: Vec::new(),
        }
    }
    /// Dot spacing; it scales with zoom.
    pub fn spacing(mut self, spacing: Pixels) -> Self {
        self.spacing = spacing;
        self
    }
    /// Pan offset, so the dots travel with the cards.
    pub fn offset(mut self, offset: Point<Pixels>) -> Self {
        self.offset = offset;
        self
    }
    /// Places an element at a position on the visible ground.
    pub fn place(mut self, at: Point<Pixels>, element: impl IntoElement) -> Self {
        self.items.push((at, element.into_any_element()));
        self
    }
    /// A line from one card's edge to another's: where something came from.
    /// `live` draws it in the agent's colour.
    pub fn link(mut self, from: Point<Pixels>, to: Point<Pixels>, live: bool) -> Self {
        self.links.push((from, to, live));
        self
    }
}

impl Default for Ground {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for Ground {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let spacing = self.spacing;
        let offset = self.offset;
        let links = self.links;
        div()
            .id("ground")
            .role(Role::Canvas)
            .aria_label("Workspace canvas")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(p.surface.canvas)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds: Bounds<Pixels>, _, window, _| {
                        let s = f32::from(spacing).max(6.);
                        let ox = f32::from(offset.x).rem_euclid(s);
                        let oy = f32::from(offset.y).rem_euclid(s);
                        let w = f32::from(bounds.size.width);
                        let h = f32::from(bounds.size.height);
                        let dot = px(1.5);
                        let mut y = oy;
                        while y < h {
                            let mut x = ox;
                            while x < w {
                                let at = bounds.origin + point(px(x), px(y));
                                window.paint_quad(
                                    fill(Bounds::new(at, size(dot, dot)), p.text.quaternary)
                                        .corner_radii(px(0.75)),
                                );
                                x += s;
                            }
                            y += s;
                        }
                        for (from, to, live) in &links {
                            let a = bounds.origin + *from;
                            let b = bounds.origin + *to;
                            let dx = (f32::from(b.x) - f32::from(a.x)).abs() * 0.5;
                            let mut path = PathBuilder::stroke(px(1.5));
                            path.move_to(a);
                            path.cubic_bezier_to(
                                b,
                                a + point(px(dx), px(0.)),
                                b - point(px(dx), px(0.)),
                            );
                            if let Ok(path) = path.build() {
                                let color = if *live {
                                    p.accent.opacity(0.7)
                                } else {
                                    p.control.border
                                };
                                window.paint_path(path, color);
                            }
                            for end in [a, b] {
                                let r = px(3.);
                                window.paint_quad(
                                    fill(
                                        Bounds::new(end - point(r, r), size(r * 2., r * 2.)),
                                        if *live { p.accent } else { p.text.tertiary },
                                    )
                                    .corner_radii(r),
                                );
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(
                self.items
                    .into_iter()
                    .map(|(at, el)| div().absolute().left(at.x).top(at.y).child(el)),
            )
    }
}

/// The minimal top of an open card: the way back, what it is, and a few actions.
#[derive(IntoElement)]
pub struct OpenCardTop {
    workspace: SharedString,
    title: SharedString,
    address: Option<SharedString>,
    secure: bool,
    actions: Vec<AnyElement>,
    leading_inset: Pixels,
    on_back: Option<Handler>,
}

impl OpenCardTop {
    pub fn new(workspace: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            workspace: workspace.into(),
            title: title.into(),
            address: None,
            secure: true,
            actions: Vec::new(),
            leading_inset: px(0.),
            on_back: None,
        }
    }
    /// The short address shown in place of the title (host and path, no query).
    pub fn address(mut self, address: impl Into<SharedString>, secure: bool) -> Self {
        self.address = Some(address.into());
        self.secure = secure;
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    /// Room for the window's own controls when the sidebar is hidden.
    pub fn leading_inset(mut self, inset: Pixels) -> Self {
        self.leading_inset = inset;
        self
    }
    pub fn on_back(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_back = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for OpenCardTop {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let back = div()
            .id("back-to-canvas")
            .role(Role::Button)
            .aria_label(format!("Back to {}", self.workspace))
            .aria_keyshortcuts("Escape")
            .flex()
            .items_center()
            .gap(space::S4)
            .h(px(28.))
            .pl(space::S4)
            .pr(space::S8)
            .rounded(radius::BUTTON)
            .text_step(text::BODY)
            .text_color(p.text.secondary)
            .cursor_pointer()
            .hover(move |s| s.bg(p.control.fill).text_color(p.text.primary))
            .child(
                Icon::new(IconName::ArrowLeft)
                    .size(px(16.))
                    .color(p.text.secondary),
            )
            .child(self.workspace)
            .when_some(self.on_back, |el, h| el.on_click(move |_, w, cx| h(w, cx)));

        let center = div()
            .id("open-card-address")
            .role(Role::Heading)
            .aria_label(self.address.clone().unwrap_or(self.title.clone()))
            .flex()
            .items_center()
            .justify_center()
            .gap(space::S6)
            .h(px(30.))
            .px(space::S12)
            .min_w(px(280.))
            .max_w(px(560.))
            .rounded(radius::BUTTON)
            .bg(p.control.fill)
            .border_1()
            .border_color(p.separator)
            .text_step(text::BODY)
            .text_color(p.text.primary)
            .when(self.address.is_some(), |el| {
                el.child(
                    Icon::new(if self.secure {
                        IconName::Lock
                    } else {
                        IconName::Alert
                    })
                    .size(px(13.))
                    .color(if self.secure {
                        p.text.tertiary
                    } else {
                        p.status.warning
                    }),
                )
            })
            .child(div().one_line().child(self.address.unwrap_or(self.title)));

        div()
            .h(px(48.))
            .flex_none()
            .flex()
            .items_center()
            .pl(space::S12 + self.leading_inset)
            .pr(space::S12)
            .gap(space::S12)
            .bg(p.surface.chrome)
            .border_b_1()
            .border_color(p.separator)
            .ui_font()
            .child(div().flex_1().flex().child(back))
            .child(center)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_end()
                    .gap(space::S4)
                    .children(self.actions),
            )
    }
}

/// A small zoom readout and control for the canvas corner.
pub fn zoom_control(percent: u32, cx: &App) -> impl IntoElement {
    let look = cx.look();
    let p = look.palette;
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded(radius::BUTTON + px(3.))
        .bg(p.surface.overlay)
        .border_1()
        .border_color(p.separator)
        .shadow(look.depth(crate::look::Elevation::Flat))
        .ui_font()
        .child(Button::icon("zoom-out", IconName::Minus, "Zoom out").size(ButtonSize::Regular))
        .child(
            div()
                .w(px(44.))
                .text_center()
                .text_step(text::CALLOUT)
                .medium()
                .text_color(p.text.secondary)
                .child(format!("{percent}%")),
        )
        .child(Button::icon("zoom-in", IconName::Add, "Zoom in").size(ButtonSize::Regular))
}
