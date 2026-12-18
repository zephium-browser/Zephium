use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, App, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, ParentElement,
    Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::icon::{Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Look, TextStep};
use crate::style::{focus_ring, focus_visible, TextStyled};

pub type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
pub type ValueHandler<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// The one main action in a place, in the system accent.
    Primary,
    /// Ordinary actions on a quiet fill.
    Secondary,
    /// Quiet actions inside rows, bars and cards.
    Ghost,
    /// Cannot be undone.
    Danger,
}

/// The three AppKit control sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSize {
    Small,
    Regular,
    Large,
}

impl ButtonSize {
    pub fn height(self) -> Pixels {
        match self {
            Self::Small => size::CONTROL_SMALL,
            Self::Regular => size::CONTROL,
            Self::Large => size::CONTROL_LARGE,
        }
    }
    pub fn radius(self) -> Pixels {
        match self {
            Self::Small => radius::CONTROL,
            Self::Regular | Self::Large => radius::BUTTON,
        }
    }
    fn pad(self) -> Pixels {
        match self {
            Self::Small => px(10.),
            Self::Regular => space::S12,
            Self::Large => px(14.),
        }
    }
    fn step(self) -> TextStep {
        match self {
            Self::Small => text::SUBHEAD,
            Self::Regular | Self::Large => text::BODY,
        }
    }
    fn icon(self) -> Pixels {
        match self {
            Self::Small => size::ICON_SMALL,
            Self::Regular | Self::Large => size::ICON,
        }
    }
}

/// A pointer state drawn whatever the pointer does, so every state can be
/// seen side by side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appear {
    #[default]
    Rest,
    Hover,
    Pressed,
}

/// How a kind of button paints at rest, under the pointer and pressed.
pub struct Paint {
    pub bg: Hsla,
    pub fg: Hsla,
    pub icon: Hsla,
    pub hover: Hsla,
    pub press: Hsla,
}

pub fn paint(kind: ButtonKind, look: &Look) -> Paint {
    let p = &look.palette;
    let filled = |bg: Hsla| Paint {
        bg,
        fg: p.text.on_accent,
        icon: p.text.on_accent,
        hover: bg.blend(gpui::white().opacity(0.1)),
        press: bg.blend(gpui::black().opacity(0.14)),
    };
    match kind {
        ButtonKind::Primary => filled(p.accent),
        ButtonKind::Danger => filled(p.status.danger),
        ButtonKind::Secondary => Paint {
            bg: p.control.fill,
            fg: p.text.primary,
            icon: p.text.secondary,
            hover: p.control.hover,
            press: p.control.pressed,
        },
        ButtonKind::Ghost => Paint {
            bg: gpui::transparent_black(),
            fg: p.text.primary,
            icon: p.text.secondary,
            hover: p.control.fill,
            press: p.control.pressed,
        },
    }
}

/// A focus handle kept for an element across frames, so stateless parts
/// still take keyboard focus and show the ring when reached by keyboard.
pub fn focus_handle(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window
        .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone()
}

/// Return and Space press a focused control, as on every platform.
pub fn presses(key: &str) -> bool {
    matches!(key, "enter" | "space")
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
    appear: Appear,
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
            size: ButtonSize::Regular,
            selected: false,
            disabled: false,
            focused: false,
            full_width: false,
            appear: Appear::Rest,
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
    /// On, for a button that toggles.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Draws the keyboard focus ring whatever the keyboard says, for owners
    /// that keep focus themselves.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
    /// Draws a pointer state as if the pointer were there.
    pub fn appear(mut self, appear: Appear) -> Self {
        self.appear = appear;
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let focus = (!self.disabled).then(|| focus_handle(&self.id, window, cx));
        let ring = self.focused || focus.as_ref().is_some_and(|f| focus_visible(f, window));
        let p = look.palette;
        let paint = paint(self.kind, &look);
        let icon_only = self.label.is_none();
        let size = self.size;
        let height = size.height();
        let bg = match self.appear {
            Appear::Hover => paint.hover,
            Appear::Pressed => paint.press,
            Appear::Rest if self.selected => p.selection.inactive,
            Appear::Rest => paint.bg,
        };
        let name = self.accessible.clone().or(self.label.clone());

        let mut el = div()
            .id(self.id)
            .role(Role::Button)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(if size == ButtonSize::Small {
                space::S4
            } else {
                space::S6
            })
            .h(height)
            .rounded(size.radius())
            .bg(bg)
            .text_color(paint.fg)
            .ui_font()
            .text_step(size.step())
            .when(
                self.kind == ButtonKind::Primary || self.kind == ButtonKind::Danger,
                |el| el.medium(),
            );
        if let Some(name) = name {
            el = el.aria_label(name);
        }
        if icon_only {
            el = el.w(height);
        } else {
            el = el.px(size.pad());
            if self.icon.is_some() {
                el = el.pl(size.pad() - space::S2);
            }
        }
        if self.full_width {
            el = el.w_full();
        }
        if self.disabled {
            el = el.opacity(0.4).aria_disabled(true);
        } else {
            let (hover, press) = (paint.hover, paint.press);
            el = el.hover(move |s| s.bg(hover)).active(move |s| s.bg(press));
            if let Some(focus) = &focus {
                // A click acts without taking the keyboard from where it was;
                // Tab still reaches the button.
                el = el
                    .track_focus(focus)
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.prevent_default()
                    });
            }
            if let Some(handler) = self.on_click {
                let key = handler.clone();
                el = el
                    .on_click(move |_, window, cx| handler(window, cx))
                    .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                        if presses(&e.keystroke.key) {
                            cx.stop_propagation();
                            key(window, cx);
                        }
                    });
            }
        }
        let icon_color = if self.selected {
            p.text.primary
        } else {
            paint.icon
        };
        let shortcut_color = if matches!(self.kind, ButtonKind::Primary | ButtonKind::Danger) {
            paint.fg.opacity(0.7)
        } else {
            p.text.tertiary
        };
        el.when_some(self.icon, |el, icon| {
            el.child(Icon::new(icon).size(size.icon()).color(icon_color))
        })
        .when_some(self.label, |el, label| el.child(label))
        .when_some(self.shortcut, |el, keys| {
            el.child(
                div()
                    .ml(space::S2)
                    .font_weight(gpui::FontWeight::NORMAL)
                    .text_color(shortcut_color)
                    .child(keys),
            )
        })
        .when_some(self.trailing_icon, |el, icon| {
            el.child(Icon::new(icon).size(size::ICON_SMALL).color(paint.icon))
        })
        .when(ring, |el| el.child(focus_ring(size.radius(), &look)))
    }
}

/// Keyboard keys, as a quiet hint beside an action.
#[derive(IntoElement)]
pub struct Keys(pub SharedString);

impl RenderOnce for Keys {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        div()
            .flex_none()
            .px(space::S4)
            .min_w(px(18.))
            .h(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::SMALL)
            .bg(p.control.fill)
            .text_step(text::SUBHEAD)
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(p.text.secondary)
            .child(self.0)
    }
}
