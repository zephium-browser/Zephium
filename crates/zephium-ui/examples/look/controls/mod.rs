//! Zephium's controls. Values come in and choices go out; nothing here knows
//! the product.

mod button;
mod choice;
mod field;
mod marks;
mod menu;
mod row;
mod slide;
mod slip;

pub use button::{Button, ButtonKind, ButtonSize, MenuButton, SplitButton};
pub use choice::{Check, Checked, Chip, Segment, Segmented};
pub use field::{SearchField, TextField};
pub use marks::{
    to_render, AppIcon, AppTile, Avatar, Badge, KeyHint, Progress, RunMark, RunState, Tone,
};
pub use menu::{Menu, MenuItem, Tooltip};
pub use row::{ListRow, TabRow};
pub use slide::{Slider, Switch};
pub use slip::{Place, Slip};

use std::rc::Rc;

use gpui::{
    App, ElementId, Entity, FocusHandle, Font, FontFeatureTag, FontFeatures, FontWeight,
    InteractiveElement, KeyDownEvent, MouseButton, StatefulInteractiveElement, Styled, Window,
};

use crate::tokens::{text, Step};

pub type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
pub type Changed<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// Where the pointer is on a control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pointer {
    #[default]
    Away,
    Over,
    Down,
}

/// What every control shares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// A pointer state to draw whatever the pointer does, for the gallery.
    pub pointer: Option<Pointer>,
    /// The keyboard is here, for owners that keep focus themselves.
    pub focused: bool,
    pub disabled: bool,
}

/// The shared states as builder calls.
macro_rules! held {
    ($name:ident) => {
        impl $name {
            pub fn pointer(mut self, pointer: $crate::controls::Pointer) -> Self {
                self.held.pointer = Some(pointer);
                self
            }
            pub fn focused(mut self, focused: bool) -> Self {
                self.held.focused = focused;
                self
            }
            pub fn disabled(mut self, disabled: bool) -> Self {
                self.held.disabled = disabled;
                self
            }
        }
    };
}
pub(crate) use held;

/// One control's pointer and focus, kept across frames.
pub struct Touch {
    pointer: Entity<Pointer>,
    focus: FocusHandle,
    held: Held,
}

impl Touch {
    pub fn new(id: &ElementId, held: Held, window: &mut Window, cx: &mut App) -> Self {
        let pointer = window.use_keyed_state((id.clone(), "pointer"), cx, |_, _| Pointer::Away);
        let focus = window
            .use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        Self {
            pointer,
            focus,
            held,
        }
    }

    pub fn pointer(&self, cx: &App) -> Pointer {
        if self.held.disabled {
            return Pointer::Away;
        }
        self.held.pointer.unwrap_or(*self.pointer.read(cx))
    }

    /// The keyboard is here and was used to get here.
    pub fn shows_focus(&self, window: &Window) -> bool {
        !self.held.disabled
            && (self.held.focused
                || self.focus.is_focused(window) && window.last_input_was_keyboard())
    }

    /// Follows the pointer, takes the keyboard and runs `press` for a click,
    /// Return or Space.
    pub fn wire<E>(&self, el: E, press: Option<Handler>) -> E
    where
        E: InteractiveElement + StatefulInteractiveElement + Styled,
    {
        if self.held.disabled {
            return el.aria_disabled(true);
        }
        let set = |pointer: &Entity<Pointer>, to: Pointer| {
            let pointer = pointer.clone();
            move |cx: &mut App| {
                pointer.update(cx, |p, cx| {
                    if *p != to {
                        *p = to;
                        cx.notify();
                    }
                })
            }
        };
        let (over, away) = (
            set(&self.pointer, Pointer::Over),
            set(&self.pointer, Pointer::Away),
        );
        let (down, up) = (
            set(&self.pointer, Pointer::Down),
            set(&self.pointer, Pointer::Over),
        );
        let left = set(&self.pointer, Pointer::Away);
        let el = el
            .track_focus(&self.focus)
            .on_hover(move |inside, _, cx| if *inside { over(cx) } else { away(cx) })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                // A click acts without taking the keyboard from where it was.
                window.prevent_default();
                down(cx);
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up(cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| left(cx));
        let Some(press) = press else {
            return el;
        };
        let keys = press.clone();
        el.on_click(move |_, window, cx| press(window, cx))
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    keys(window, cx);
                }
            })
    }
}

/// Letters stay apart, as joined ones look like a slip at small sizes.
fn features(figures: bool) -> FontFeatures {
    let tag = FontFeatureTag::expect_valid;
    FontFeatures::new([(tag(*b"liga"), 0), (tag(*b"tnum"), u32::from(figures))])
}

impl Step {
    /// The face at this step's weight, for words painted by hand.
    pub fn font(&self) -> Font {
        Font {
            weight: FontWeight(self.weight),
            features: features(false),
            ..gpui::font(text::FAMILY)
        }
    }
}

/// Type steps on any element.
pub trait Typed: Styled + Sized {
    fn step(self, step: Step) -> Self {
        self.font_family(text::FAMILY)
            .text_size(step.size)
            .line_height(step.line)
            .font_weight(FontWeight(step.weight))
            .font_features(features(false))
    }

    /// Figures of one width, for tables and prices.
    fn figures(self) -> Self {
        self.font_features(features(true))
    }

    /// One line that ends in an ellipsis.
    fn one_line(self) -> Self {
        self.whitespace_nowrap().overflow_hidden().text_ellipsis()
    }
}

impl<T: Styled> Typed for T {}
