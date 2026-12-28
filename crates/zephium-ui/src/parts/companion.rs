//! What stands beside the canvas or a page where the agent is: the line to
//! say something in, the question that waits, and what is worked on or ready
//! elsewhere.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, App, ElementId, ImageSource, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement, RenderImage, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
};

use super::{Handler, Held, Touch, Typed as _};
use crate::material::focus_ring;
use crate::tokens::{line, radius, size, space, text, ActiveLook};

/// The line to say something in. `end` stands at its end: to speak, or to
/// send what is written.
#[derive(IntoElement)]
pub struct Speaking {
    pub words: AnyElement,
    pub end: AnyElement,
}

impl RenderOnce for Speaking {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_end()
            .gap(space::s4())
            .pl(space::s6())
            .pr(space::s6())
            .py(space::s2())
            .min_h(size::control_l())
            .rounded(size::control_l() / 2.)
            .bg(look.fill.quiet)
            .child(div().flex_1().min_w_0().child(self.words))
            .child(div().flex_none().pb(space::s4()).child(self.end))
    }
}

/// The name over several of them.
pub fn over(name: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    div()
        .px(space::s8())
        .pb(space::s6())
        .step(text::small())
        .text_color(cx.look().ink.tertiary)
        .child(name.into())
}

/// A piece of work as it is known by: what it looks like, what it is and
/// where it stands.
#[derive(IntoElement)]
pub struct Piece {
    id: ElementId,
    name: SharedString,
    line: SharedString,
    picture: Option<Arc<RenderImage>>,
    mark: AnyElement,
    press: Option<Handler>,
    when: SharedString,
}

/// How large what it looks like is.
const PLATE: (f32, f32) = (64., 40.);

impl Piece {
    pub fn new(
        id: impl Into<ElementId>,
        mark: impl IntoElement,
        name: impl Into<SharedString>,
        line: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            line: line.into(),
            picture: None,
            mark: mark.into_any_element(),
            press: None,
            when: SharedString::default(),
        }
    }
    /// When it was, said after its words to tell it from one that reads the
    /// same.
    pub fn when(mut self, when: SharedString) -> Self {
        self.when = when;
        self
    }
    pub fn picture(mut self, picture: Option<Arc<RenderImage>>) -> Self {
        self.picture = picture;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Piece {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let tone = warm.tone(
            gpui::transparent_black(),
            look.fill.quiet.opacity(0.42),
            look.fill.quiet_pressed,
        );
        let corner = radius::row();
        let plate = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(gpui::px(PLATE.0))
            .h(gpui::px(PLATE.1))
            .rounded(corner)
            .overflow_hidden()
            .bg(look.fill.quiet)
            .map(|el| match self.picture {
                Some(picture) => el
                    .border(line::edge())
                    .border_color(look.fill.quiet_on)
                    .child(
                        img(ImageSource::Render(picture))
                            .size_full()
                            .rounded(corner)
                            .object_fit(ObjectFit::Cover),
                    ),
                None => el.child(self.mark),
            });
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(match self.when.is_empty() {
                true => format!("{}. {}", self.name, self.line),
                false => format!("{}. {}. {}", self.name, self.line, self.when),
            })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s12())
            .p(space::s8())
            .rounded(radius::card())
            .bg(tone)
            .child(plate)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(self.name),
                    )
                    .child(
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(look.ink.secondary)
                            .child(self.line),
                    ),
            )
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::card(), &look))
            });
        touch.wire(el, self.press)
    }
}
