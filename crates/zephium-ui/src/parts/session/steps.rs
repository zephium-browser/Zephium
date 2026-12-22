//! What it did, folded to a few lines. The one it is at stands out; the
//! others are there for whoever wants to know.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, ClickEvent, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::Scale;
use crate::parts::answer::words;
use crate::parts::{Handler, RunMark, RunState, Turning, Typed as _};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook};

#[derive(Clone)]
pub struct Step {
    pub sign: Sign,
    pub words: SharedString,
    /// How long it took, or how much it was.
    pub end: SharedString,
    /// None once it is over.
    pub now: Option<Turning>,
    pub failed: bool,
    pub press: Option<Handler>,
}

#[derive(IntoElement)]
pub struct Steps {
    pub id: SharedString,
    pub steps: Vec<Step>,
    pub scale: Scale,
}

impl Steps {
    pub const ROW: f32 = 26.;
}

impl RenderOnce for Steps {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        div()
            .flex()
            .flex_col()
            .children(self.steps.into_iter().enumerate().map(|(i, step)| {
                let live = step.now.is_some();
                let ink = if live {
                    look.ink.primary
                } else {
                    look.ink.secondary
                };
                let mark = match step.now {
                    Some(turning) => RunMark::new(RunState::Working(turning))
                        .size(s.of(size::mark()))
                        .into_any_element(),
                    None => Glyph::new(if step.failed { Sign::Wrong } else { step.sign })
                        .size(s.of(size::icon_s()))
                        .color(if step.failed {
                            look.status.bad.text
                        } else {
                            look.ink.tertiary
                        })
                        .into_any_element(),
                };
                let spoken = step.words.clone();
                div()
                    .id((self.id.clone(), i))
                    .flex()
                    .items_center()
                    .gap(s.of(space::s8()))
                    .h(s.at(Self::ROW))
                    .px(s.of(space::s8()))
                    .mx(s.of(-space::s8()))
                    .rounded(s.of(radius::row()))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .w(s.of(size::icon_s()))
                            .child(mark),
                    )
                    .child(div().flex_1().min_w_0().child(words(
                        step.words,
                        text::body(),
                        1,
                        ink,
                        s,
                    )))
                    .when(!step.end.is_empty(), |el| {
                        el.child(
                            words(step.end, text::small(), 1, look.ink.tertiary, s)
                                .flex_none()
                                .figures(),
                        )
                    })
                    .when_some(step.press, |el, press| {
                        el.role(Role::Button)
                            .aria_label(spoken)
                            .tab_index(0)
                            .cursor_pointer()
                            .hover(|el| el.bg(look.fill.quiet_hover))
                            .on_click(move |_: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                press(window, cx);
                            })
                    })
            }))
    }
}
