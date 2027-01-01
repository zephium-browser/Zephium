//! The space's name over the list, and a workspace in the hand.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Context, ElementId, InteractiveElement, IntoElement, ParentElement, Render,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use crate::material::{focus_ring, Lit, Reach, Relief};
use crate::parts::{Handler, Held, Name, Pointer, Touch, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth};

pub struct Ghost(pub SharedString);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .items_center()
            .h(size::row())
            .px(space::s12())
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .step(text::label())
            .text_color(look.ink.primary)
            .max_w(size::card())
            .lit(radius::groove(), look.edge(Relief::Raised, Reach::Panel))
            .child(div().min_w_0().one_line().child(self.0.clone()))
    }
}

/// The name of the space over its workspaces.
#[derive(IntoElement)]
pub(super) struct SpaceName {
    pub mark: Option<(Sign, u8)>,
    pub name: SharedString,
    pub open: bool,
    pub press: Option<Handler>,
}

impl RenderOnce for SpaceName {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let opens = self.press.is_some();
        let held = Held {
            pointer: (self.open && opens).then_some(Pointer::Over),
            ..Held::default()
        };
        let id = ElementId::from("space");
        let touch = Touch::new(&id, held, window, cx);
        let heat = if opens {
            touch.warm(window, cx).heat
        } else {
            0.
        };
        let ink = look.ink.primary;
        let label = SharedString::from(format!("Space: {}. Switch space", self.name));
        let el = div()
            .id(id)
            .relative()
            .flex()
            .items_center()
            .gap(space::s6())
            .h(size::control_m())
            .px(space::s8())
            .rounded(radius::groove())
            .bg(look.fill.quiet.opacity(0.6 * heat))
            .step(text::title())
            .text_color(ink)
            .whitespace_nowrap()
            .min_w_0()
            .when_some(self.mark, |el, (sign, color)| {
                let tint = match color {
                    1 => look.accent.text,
                    2 => look.status.good.text,
                    3 => look.status.wait.text,
                    4 => look.status.bad.text,
                    _ => ink,
                };
                el.child(Glyph::new(sign).size(size::icon_s()).color(tint))
            })
            .child(div().min_w_0().child(Name::new(self.name)))
            .when(opens, |el| {
                // Its arrows come with the pointer.
                el.role(Role::Button).aria_label(label).child(
                    div().opacity(heat).child(
                        Glyph::new(Sign::Unfold)
                            .size(size::icon_s())
                            .color(look.ink.secondary),
                    ),
                )
            })
            .when(opens && touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        if opens {
            touch.wire(el, self.press)
        } else {
            el
        }
    }
}
