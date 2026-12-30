//! Something said instead of rows: a question, how something begins, what a
//! word means. It is as high as its words.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Pixels, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use crate::parts::{Button, ButtonKind, ButtonSize, Handler, Typed};
use crate::sign::Sign;
use crate::tokens::{size, space, text, ActiveLook, Step};

/// Something that can be done.
pub struct Do {
    pub id: &'static str,
    pub name: SharedString,
    pub keys: SharedString,
    pub kind: ButtonKind,
    pub press: Handler,
}

/// What can be done, as buttons beside each other.
pub fn buttons(does: Vec<Do>, more: Vec<(Sign, Do)>, held: bool) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s8())
        .children(does.into_iter().map(|does| {
            let press = does.press;
            Button::new(does.id, does.name)
                .size(ButtonSize::Large)
                .kind(does.kind)
                .instead(does.keys, held)
                .on_press(move |window, cx| press(window, cx))
        }))
        .children(more.into_iter().map(|(sign, more)| {
            let press = more.press;
            Button::icon(more.id, sign, more.name)
                .size(ButtonSize::Large)
                .help_keys(more.keys)
                .on_press(move |window, cx| press(window, cx))
        }))
}

/// How many lines these words take in this room.
fn lines(words: &SharedString, step: Step, wide: Pixels, window: &Window) -> usize {
    let mut run = window.text_style().to_run(words.len());
    run.font.weight = gpui::FontWeight(step.weight);
    let system = window.text_system();
    let shaped = system.shape_text(words.clone(), step.size, &[run], Some(wide), None);
    shaped.map_or(1, |all| {
        all.iter()
            .map(|line| line.wrap_boundaries().len() + 1)
            .sum()
    })
}

/// The most lines a title and each thing said below it has.
const MOST: usize = 3;

#[derive(Default, IntoElement)]
pub struct Says {
    /// Drawn [`size::launcher_lead`] large.
    pub lead: Option<AnyElement>,
    pub title: SharedString,
    /// Quieter, right after it.
    pub aside: SharedString,
    pub lines: Vec<SharedString>,
    /// The least lines it has room for, while they are still on their way.
    pub room: usize,
    /// Something to choose, [`size::control_l`] high.
    pub inside: Option<AnyElement>,
    pub does: Vec<Do>,
    /// Its keys are held, so each button shows its own.
    pub held: bool,
    /// Rows go on below it.
    pub followed: bool,
    /// What it is about, at the right.
    pub end: Option<AnyElement>,
    /// A press on its words.
    pub press: Option<Handler>,
}

impl Says {
    fn wide(&self) -> Pixels {
        let end = match self.end {
            Some(_) => size::launcher_face().0 + space::s24(),
            None => space::s24(),
        };
        size::launcher() - size::launcher_words() - end
    }

    fn foot(&self) -> Pixels {
        if self.followed {
            space::s12()
        } else {
            edge()
        }
    }

    /// With the room around it.
    pub fn height(&self, window: &Window) -> Pixels {
        let wide = self.wide();
        let title = lines(&self.title, text::title(), wide, window).min(MOST);
        let said = self.lines.iter().filter(|line| !line.is_empty());
        let said = said.map(|line| lines(line, text::about(), wide, window).min(MOST));
        let said = said.sum::<usize>().max(self.room);
        let mut high = edge() + text::title().line * title as f32 + self.foot();
        if said > 0 {
            high += space::s4() + text::about().line * said as f32;
        }
        if self.inside.is_some() {
            high += space::s16() + size::control_l();
        }
        if !self.does.is_empty() {
            high += space::s16() + size::control_l();
        }
        high
    }
}

/// The room above it, and below where nothing follows.
fn edge() -> Pixels {
    size::launcher_edge() + space::s4()
}

impl RenderOnce for Says {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (high, wide, foot) = (self.height(window), self.wide(), self.foot());
        let said = self.lines.into_iter().filter(|line| !line.is_empty());
        let said: Vec<_> = said
            .map(|line| {
                div()
                    .w(wide)
                    .step(text::about())
                    .text_color(look.ink.secondary)
                    .lines(MOST)
                    .child(line)
            })
            .collect();
        let below = |el: AnyElement| div().pt(space::s16()).child(el);
        div()
            .id("launcher-says")
            .role(Role::Group)
            .aria_label(self.title.clone())
            .relative()
            .flex()
            .flex_none()
            .w_full()
            .h(high)
            .pt(edge())
            .pb(foot)
            .pl(size::launcher_words())
            .pr(space::s24())
            .children(self.lead.map(|lead| {
                div()
                    .absolute()
                    .left(size::launcher_edge())
                    .top(edge() + (text::title().line - size::launcher_lead()) / 2.)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(size::launcher_lead())
                    .child(lead)
            }))
            .when_some(self.press, |el, press| {
                el.on_click(move |_, window, cx| press(window, cx))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .w(wide)
                            .gap(space::s8())
                            .step(text::title())
                            .text_color(look.ink.primary)
                            .child(div().min_w_0().lines(MOST).child(self.title))
                            .when(!self.aside.is_empty(), |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .step(text::about())
                                        .text_color(look.ink.secondary)
                                        .child(self.aside),
                                )
                            }),
                    )
                    .when(!said.is_empty(), |el| {
                        el.child(div().pt(space::s4()).children(said))
                    })
                    .children(self.inside.map(below))
                    .when(!self.does.is_empty(), |el| {
                        let does = buttons(self.does, Vec::new(), self.held);
                        el.child(below(does.into_any_element()))
                    }),
            )
            .children(
                self.end
                    .map(|end| div().flex().flex_none().items_center().child(end)),
            )
    }
}
