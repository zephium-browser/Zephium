use std::rc::Rc;

use gpui::{
    div, point, px, App, BoxShadow, ElementId, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    Window,
};

use gpui::prelude::FluentBuilder as _;

use crate::icon::{Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Look};
use crate::style::TextStyled;

pub type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
pub type ValueHandler<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// The one main action in a place.
    Primary,
    /// Ordinary actions.
    Secondary,
    /// Quiet actions inside rows, bars and cards.
    Ghost,
    /// Hands work to an agent.
    Agent,
    /// Cannot be undone.
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSize {
    Small,
    Medium,
    Large,
}

impl ButtonSize {
    fn height(self) -> Pixels {
        match self {
            Self::Small => size::CONTROL_SM,
            Self::Medium => size::CONTROL,
            Self::Large => size::CONTROL_LG,
        }
    }
    fn radius(self) -> Pixels {
        match self {
            Self::Small => radius::SM,
            Self::Medium => radius::MD,
            Self::Large => px(10.),
        }
    }
    fn pad(self) -> Pixels {
        match self {
            Self::Small => space::S4,
            Self::Medium => space::S5,
            Self::Large => space::S6,
        }
    }
}

struct Paint {
    bg: Hsla,
    fg: Hsla,
    icon: Hsla,
    border: Option<Hsla>,
    hover: Hsla,
    press: Hsla,
    depth: Vec<BoxShadow>,
}

fn paint(kind: ButtonKind, look: &Look) -> Paint {
    let p = &look.palette;
    let inner = |a: f32| BoxShadow {
        color: gpui::white().opacity(a),
        offset: point(px(0.), px(1.)),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: true,
    };
    let lift = |a: f32| BoxShadow {
        color: p.shadow.opacity(a),
        offset: point(px(0.), px(1.)),
        blur_radius: px(2.),
        spread_radius: px(0.),
        inset: false,
    };
    let dark = look.is_dark();
    match kind {
        ButtonKind::Primary => Paint {
            bg: p.solid,
            fg: p.on_solid,
            icon: p.on_solid.opacity(0.8),
            border: None,
            hover: p.solid.opacity(0.88),
            press: p.solid.opacity(0.78),
            depth: vec![
                inner(if dark { 0.5 } else { 0.14 }),
                lift(if dark { 0.5 } else { 0.18 }),
            ],
        },
        ButtonKind::Secondary => Paint {
            bg: if dark { p.raised } else { p.surface },
            fg: p.ink,
            icon: p.ink_soft,
            border: Some(p.line_strong),
            hover: if dark {
                p.raised.blend(p.hover)
            } else {
                p.sunken
            },
            press: p.press,
            depth: vec![lift(if dark { 0.4 } else { 0.06 })],
        },
        ButtonKind::Ghost => Paint {
            bg: gpui::transparent_black(),
            fg: p.ink,
            icon: p.ink_soft,
            border: None,
            hover: p.hover,
            press: p.press,
            depth: vec![],
        },
        ButtonKind::Agent => Paint {
            bg: p.accent,
            fg: gpui::white(),
            icon: gpui::white().opacity(0.85),
            border: None,
            hover: p.accent.opacity(0.9),
            press: p.accent.opacity(0.8),
            depth: vec![inner(0.2), lift(if dark { 0.5 } else { 0.2 })],
        },
        ButtonKind::Danger => Paint {
            bg: p.danger,
            fg: gpui::white(),
            icon: gpui::white().opacity(0.85),
            border: None,
            hover: p.danger.opacity(0.9),
            press: p.danger.opacity(0.8),
            depth: vec![inner(0.18), lift(if dark { 0.5 } else { 0.18 })],
        },
    }
}

/// A button with a label and optionally an icon and a shortcut hint.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    accessible: Option<SharedString>,
    icon: Option<IconName>,
    trailing_icon: Option<IconName>,
    shortcut: Option<SharedString>,
    kind: ButtonKind,
    size: ButtonSize,
    selected: bool,
    disabled: bool,
    focused: bool,
    full_width: bool,
    on_click: Option<Handler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            label: Some(label.into()),
            ..Self::bare(id)
        }
    }

    /// A square button showing only an icon. `name` is what assistive
    /// technology reads and what the tooltip says.
    pub fn icon(id: impl Into<ElementId>, icon: IconName, name: impl Into<SharedString>) -> Self {
        Self {
            icon: Some(icon),
            accessible: Some(name.into()),
            kind: ButtonKind::Ghost,
            ..Self::bare(id)
        }
    }

    fn bare(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            accessible: None,
            icon: None,
            trailing_icon: None,
            shortcut: None,
            kind: ButtonKind::Secondary,
            size: ButtonSize::Medium,
            selected: false,
            disabled: false,
            focused: false,
            full_width: false,
            on_click: None,
        }
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
    pub fn leading(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn trailing(mut self, icon: IconName) -> Self {
        self.trailing_icon = Some(icon);
        self
    }
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Draws the keyboard focus ring (the owner knows where focus is).
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let paint = paint(self.kind, &look);
        let icon_only = self.label.is_none();
        let height = self.size.height();
        let icon_size = if self.size == ButtonSize::Large {
            size::ICON_LG
        } else if self.size == ButtonSize::Small {
            size::ICON_SM
        } else {
            size::ICON
        };
        let bg = if self.selected { p.selected } else { paint.bg };
        let mut depth = paint.depth.clone();
        if self.focused {
            depth.extend(look.focus_ring());
        }
        let name = self.accessible.clone().or(self.label.clone());
        let text_step = if self.size == ButtonSize::Small {
            text::SMALL
        } else {
            text::UI
        };

        let mut el = div()
            .id(self.id)
            .role(Role::Button)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(if self.size == ButtonSize::Small {
                space::S2
            } else {
                space::S3
            })
            .h(height)
            .rounded(self.size.radius())
            .bg(bg)
            .text_color(paint.fg)
            .ui_font()
            .medium()
            .text_step(text_step)
            .shadow(depth);
        if let Some(name) = name {
            el = el.aria_label(name);
        }
        if icon_only {
            el = el.w(height);
        } else {
            el = el.px(self.size.pad());
            if self.icon.is_some() {
                el = el.pl(self.size.pad() - px(2.));
            }
        }
        if self.full_width {
            el = el.w_full();
        }
        if let Some(border) = paint.border {
            el = el.border_1().border_color(border);
        }
        if self.disabled {
            el = el.opacity(0.42).aria_disabled(true);
        } else {
            let (hover, press) = (paint.hover, paint.press);
            el = el
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(press));
            if let Some(handler) = self.on_click {
                el = el.on_click(move |_, window, cx| handler(window, cx));
            }
        }
        let icon_color = if self.selected || icon_only && self.kind == ButtonKind::Ghost {
            if self.selected {
                p.ink
            } else {
                p.ink_soft
            }
        } else {
            paint.icon
        };
        el.when_some(self.icon, |el, icon| {
            el.child(Icon::new(icon).size(icon_size).color(icon_color))
        })
        .when_some(self.label, |el, label| el.child(label))
        .when_some(self.shortcut, |el, keys| {
            el.child(
                div()
                    .ml(space::S1)
                    .text_step(text::SMALL)
                    .font_weight(gpui::FontWeight::NORMAL)
                    .text_color(paint.fg.opacity(0.55))
                    .child(keys),
            )
        })
        .when_some(self.trailing_icon, |el, icon| {
            el.child(Icon::new(icon).size(size::ICON_SM).color(paint.icon))
        })
    }
}

/// Keyboard keys, as a hint beside an action.
#[derive(IntoElement)]
pub struct Keys(pub SharedString);

impl RenderOnce for Keys {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        div()
            .flex_none()
            .px(space::S2)
            .h(px(18.))
            .flex()
            .items_center()
            .rounded(radius::XS)
            .border_1()
            .border_color(p.line)
            .text_step(text::MICRO)
            .text_color(p.ink_faint)
            .child(self.0)
    }
}
