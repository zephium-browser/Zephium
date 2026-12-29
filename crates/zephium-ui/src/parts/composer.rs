//! The one place where something is said to an agent: what goes along above
//! the words, and below them what one adds, who answers, and sending.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window,
};

use super::{Button, ButtonKind, ButtonSize, Handler, Lead, Typed as _};
use crate::material::{Lit as _, Reach, Relief};
use crate::sign::Sign;
use crate::tokens::{radius, size, space, text, ActiveLook};

#[derive(IntoElement)]
pub struct Composer {
    /// What waits to be said after this, over everything.
    pub waits: Vec<AnyElement>,
    /// What goes along.
    pub along: Vec<AnyElement>,
    /// What the words name so far, to choose from.
    pub names: Vec<AnyElement>,
    /// Who hears it, before the words.
    pub mark: Option<AnyElement>,
    pub words: AnyElement,
    pub tools: Vec<AnyElement>,
    pub ends: Vec<AnyElement>,
    /// It lies on something that is raised itself.
    pub bare: bool,
}

impl RenderOnce for Composer {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        // Its corner is that of the round button in it, and the room around.
        let corner = size::control_m() / 2. + space::s8();
        let marked = self.mark.is_some();
        let row = || div().flex().flex_wrap().gap(space::s4());
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(space::s8())
            .p(space::s8())
            .when(!self.bare, |el| {
                el.bg(look.tone.raised)
                    .lit(corner, look.edge(Relief::Raised, Reach::Panel))
            })
            .when(!self.waits.is_empty(), |el| {
                el.child(div().flex().flex_col().children(self.waits))
            })
            .when(!self.along.is_empty(), |el| {
                el.child(row().children(self.along))
            })
            .when(!self.names.is_empty(), |el| {
                el.child(div().flex().flex_col().children(self.names))
            })
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(space::s8())
                    .when(!marked, |el| el.pt(space::s4()))
                    .children(self.mark)
                    .child(div().flex_1().min_w_0().child(self.words)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s4())
                    .when(marked, |el| el.pl(size::control_m() + space::s2()))
                    .children(self.tools)
                    .child(div().flex_1())
                    .children(self.ends),
            )
    }
}

/// Something that goes along with the words. One press leaves it out.
#[derive(IntoElement)]
pub struct Along {
    id: ElementId,
    lead: Lead,
    name: SharedString,
    leave: Option<Handler>,
}

/// More letters than these say no more about what it is.
const LONG: usize = 28;

impl Along {
    pub fn new(id: impl Into<ElementId>, lead: Lead, name: &str) -> Self {
        let name = match name.char_indices().nth(LONG) {
            Some((at, _)) => format!("{}…", name[..at].trim_end()),
            None => name.to_owned(),
        };
        Self {
            id: id.into(),
            lead,
            name: name.into(),
            leave: None,
        }
    }
    pub fn on_leave(mut self, leave: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.leave = Some(Rc::new(leave));
        self
    }
}

impl RenderOnce for Along {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s6())
            .h(size::control_m())
            .pl(space::s8())
            .when(self.leave.is_none(), |el| el.pr(space::s8()))
            .rounded(radius::row())
            .bg(look.fill.quiet)
            .child(self.lead.draw(look.ink.secondary, &look))
            .child(
                div()
                    .step(text::label())
                    .text_color(look.ink.primary)
                    .child(self.name),
            )
            .when_some(self.leave, |el, leave| {
                el.child(
                    Button::icon((self.id, "leave"), Sign::Close, "Leave it out")
                        .size(ButtonSize::Small)
                        .kind(ButtonKind::Bare)
                        .on_press(move |window, cx| leave(window, cx)),
                )
            })
    }
}
