//! The space's name over the list, the person under it, and a workspace in
//! the hand.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, Context, Div, ElementId, InteractiveElement, IntoElement, ParentElement,
    Render, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::material::{focus_ring, mix, Lit, Reach, Relief};
use crate::parts::{Avatar, Handler, Held, Pointer, Touch, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth};

#[derive(Clone)]
pub(super) struct DragWorkspace {
    pub key: u128,
    pub name: SharedString,
}

/// A workspace in the hand.
pub(super) struct Ghost(pub SharedString);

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
            .lit(radius::groove(), look.edge(Relief::Raised, Reach::Panel))
            .child(self.0.clone())
    }
}

/// The name of the space over its workspaces.
#[derive(IntoElement)]
pub(super) struct SpaceName {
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
        let ink = mix(look.ink.tertiary, look.ink.primary, heat);
        let label = SharedString::from(format!("Space: {}. Switch space", self.name));
        let el = div()
            .id(id)
            .relative()
            .flex()
            .items_center()
            .gap(space::s2())
            .h(size::control_s())
            .step(text::small())
            .text_color(ink)
            .whitespace_nowrap()
            .child(self.name)
            .when(opens, |el| {
                // Its arrows come with the pointer.
                el.role(Role::Button).aria_label(label).child(
                    div()
                        .opacity(heat)
                        .child(Glyph::new(Sign::Unfold).size(size::icon_s()).color(ink)),
                )
            })
            .when(opens && touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::badge(), &look))
            });
        if opens {
            touch.wire(el, self.press)
        } else {
            el
        }
    }
}

/// The person whose profile this is.
#[derive(IntoElement)]
pub(super) struct PersonRow {
    pub name: SharedString,
    pub sign: Option<Sign>,
    pub open: bool,
    pub press: Option<Handler>,
}

impl RenderOnce for PersonRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held {
            pointer: self.open.then_some(Pointer::Over),
            ..Held::default()
        };
        let id = ElementId::from("person");
        let touch = Touch::new(&id, held, window, cx);
        let warm = touch.warm(window, cx);
        let tone = warm.tone(
            gpui::transparent_black(),
            look.fill.quiet.opacity(0.6),
            look.fill.quiet_pressed,
        );
        let arrows = mix(look.ink.secondary, look.ink.primary, warm.heat);
        let label = SharedString::from(format!("{}. Profile", self.name));
        let el: gpui::Stateful<Div> = div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(size::control_l())
            .pl(space::s6())
            .rounded(radius::groove())
            .bg(tone)
            .child(Avatar::new(self.name.clone()).sign(self.sign))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .step(text::body())
                    .text_color(look.ink.primary)
                    .child(self.name),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(size::control_m())
                    .child(Glyph::new(Sign::Unfold).color(arrows)),
            )
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        touch.wire(el, self.press)
    }
}

/// The same row while its name is changed.
#[derive(IntoElement)]
pub(super) struct PersonEditor {
    pub name: SharedString,
    pub editor: AnyElement,
}

impl RenderOnce for PersonEditor {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(size::control_l())
            .px(space::s6())
            .rounded(radius::groove())
            .bg(cx.look().fill.quiet)
            .child(Avatar::new(self.name))
            .child(div().flex_1().min_w_0().child(self.editor))
    }
}
