//! The keys that are being pressed, as large as what is asked for.

use gpui::{div, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use crate::material::{Lit as _, Reach, Relief};
use crate::parts::{KeyHint, Typed as _};
use crate::tokens::{radius, size, space, text, ActiveLook as _};

/// One cap for each key, and an empty one before there are any.
#[derive(IntoElement)]
pub struct KeyCaps {
    keys: SharedString,
    quiet: bool,
}

impl KeyCaps {
    pub fn new(keys: impl Into<SharedString>) -> Self {
        Self {
            keys: keys.into(),
            quiet: false,
        }
    }
    /// They can't be used as they are.
    pub fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }
}

impl RenderOnce for KeyCaps {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let mut caps = KeyHint(self.keys).caps();
        let empty = caps.is_empty();
        if empty {
            caps.push(String::new());
        }
        let ink = if self.quiet {
            look.ink.tertiary
        } else {
            look.ink.primary
        };
        let side = size::launcher_key();
        div()
            .flex()
            .flex_none()
            .gap(space::s8())
            .children(caps.into_iter().map(move |cap| {
                let ground = if empty {
                    look.fill.quiet
                } else {
                    look.fill.slip
                };
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(side)
                    .min_w(side)
                    .px(space::s12())
                    .bg(ground)
                    .lit(radius::row(), look.edge(Relief::Level, Reach::Control))
                    .step(text::heading())
                    .text_color(ink)
                    .child(cap)
            }))
    }
}
