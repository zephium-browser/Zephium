//! The one place where something is said to an agent: what goes along above
//! the words, and below them what one adds, who answers, and sending.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::{Button, ButtonKind, ButtonSize, Handler, Held, Lead, Touch, Typed as _};
use crate::material::{written, Lit as _, Reach, Relief};
use crate::sign::Sign;
use crate::tokens::{radius, size, space, text, ActiveLook, Depth};

#[derive(IntoElement)]
pub struct Composer {
    pub id: ElementId,
    /// What waits to be said after this, over everything.
    pub waits: Vec<AnyElement>,
    /// What goes along.
    pub along: Vec<AnyElement>,
    /// What the words name so far, to choose from.
    pub names: Vec<AnyElement>,
    pub words: AnyElement,
    pub tools: Vec<AnyElement>,
    pub ends: Vec<AnyElement>,
    /// The keyboard is in it.
    pub writes: bool,
    /// It lies on something that is raised itself.
    pub bare: bool,
    /// A press beside the words goes to them.
    pub focus: Option<Handler>,
}

impl RenderOnce for Composer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        // Its corner is that of the round button in it, and the room around.
        let corner = size::control_m() / 2. + space::s6();
        let row = || div().flex().flex_wrap().gap(space::s4()).px(space::s2());
        let raised = look.edge(Relief::Raised, Reach::Panel);
        let lit = raised.gain(look.edge.hover_gain);
        let (tile, over) = (look.raised.tile, look.raised.tile_hover);
        let (ground, edge) = match self.writes {
            true => (over, written(&look)),
            false => (warm.tone(tile, over, over), warm.edge(raised, lit, lit)),
        };
        let el = div()
            .id(self.id)
            .flex()
            .flex_none()
            .flex_col()
            .gap(space::s6())
            .p(space::s6())
            .when(!self.bare, |el| {
                el.bg(ground)
                    .shadow(look.shadow(Depth::Control))
                    .lit(corner, edge)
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
                    .px(space::s4())
                    .pt(space::s4())
                    .pb(space::s2())
                    .child(self.words),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s2())
                    .children(self.tools)
                    .child(div().flex_1())
                    .children(self.ends),
            )
            .when_some(self.focus, |el, focus| {
                el.cursor_text()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| focus(window, cx))
            });
        touch.near(el)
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
