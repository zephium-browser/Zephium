//! Something to see or read, by the picture of its page, and a sheet that
//! holds what belongs together.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, RenderImage,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{site_mark, words, Scale};
use crate::parts::found::{lifted, Pane, Still};
use crate::parts::Handler;
use crate::tokens::{line, radius, space, text, ActiveLook};

#[derive(IntoElement)]
pub struct Seen {
    pub id: SharedString,
    pub still: Still,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub name: SharedString,
    pub line: SharedString,
    pub press: Handler,
    pub scale: Scale,
}

const SHOWN: (f32, f32) = (96., 60.);

impl RenderOnce for Seen {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::groove());
        let shown = match self.still {
            Still::None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(corner)
                .bg(look.fill.quiet)
                .child(site_mark(self.icon, &self.site, 24., &look, s))
                .into_any_element(),
            still => Pane {
                still,
                corner: radius::groove(),
                scale: s,
            }
            .into_any_element(),
        };
        let line = match self.line.is_empty() {
            true => self.site,
            false => self.line,
        };
        let (press, key) = (self.press.clone(), self.press);
        let ring = look.focus;
        div()
            .id(self.id)
            .role(Role::Link)
            .aria_label(self.name.clone())
            .tab_index(0)
            .cursor_pointer()
            .rounded(corner)
            .focus_visible(move |el| el.border(line::focus()).border_color(ring))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                press(window, cx);
            })
            .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                if e.keystroke.key == "enter" {
                    cx.stop_propagation();
                    key(window, cx);
                }
            })
            .flex()
            .items_center()
            .gap(s.of(space::s12()))
            .child(
                div()
                    .flex_none()
                    .w(s.at(SHOWN.0))
                    .h(s.at(SHOWN.1))
                    .child(shown),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s2()))
                    .child(words(self.name, text::label(), 2, look.ink.primary, s))
                    .child(words(line, text::small(), 2, look.ink.secondary, s)),
            )
    }
}

/// What belongs together, under its name.
#[derive(IntoElement)]
pub struct Sheet {
    pub title: Option<AnyElement>,
    pub held: AnyElement,
    pub scale: Scale,
}

/// How far what it holds stands from its edge.
pub const INSET: f32 = 20.;

impl RenderOnce for Sheet {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        div().size_full().child(
            lifted(s.of(radius::card()), &look)
                .p(s.at(INSET))
                .flex()
                .flex_col()
                .gap(s.of(space::s16()))
                .when_some(self.title, |el, title| el.child(title))
                .child(self.held),
        )
    }
}
