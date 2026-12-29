//! The one thing that stands large: its face, what it is called, and what can
//! be done with it. What is filled is what Return does.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::Face;
use crate::material::{focus_ring, Lit as _, Reach, Relief};
use crate::parts::{Button, ButtonKind, ButtonSize, Changed, Handler, Held, Touch, Typed};
use crate::sign::Sign;
use crate::tokens::{line, radius, size, space, text, ActiveLook, Step};

/// Something that can be done.
pub struct Do {
    pub id: &'static str,
    pub name: SharedString,
    pub keys: SharedString,
    pub kind: ButtonKind,
    pub press: Handler,
}

#[derive(Default, IntoElement)]
pub struct Stage {
    /// Nothing for what has no picture: then its words have all the room.
    pub face: Option<Face>,
    /// What it is, before its name, where there is no face. Drawn
    /// [`size::launcher_lead`] large.
    pub lead: Option<AnyElement>,
    pub title: SharedString,
    /// Where nothing else is to be seen, the words themselves are large.
    pub loud: bool,
    /// It runs.
    pub going: bool,
    /// What there is to say of it, the first line louder than the others.
    pub lines: Vec<SharedString>,
    pub inside: Option<AnyElement>,
    pub does: Vec<Do>,
    /// What is only a sign beside them.
    pub more: Vec<(Sign, Do)>,
    /// Its keys are held, so each button shows its own.
    pub held: bool,
    pub press: Option<Handler>,
}

impl Stage {
    /// With the room above and below it.
    pub fn height() -> Pixels {
        size::launcher_edge() + size::launcher_face().1 + space::s12()
    }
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

/// As many words as there is room for, none of them cut.
fn whole_words(
    words: &SharedString,
    step: Step,
    wide: Pixels,
    many: usize,
    window: &Window,
) -> SharedString {
    let fits = |words: &SharedString| {
        let mut run = window.text_style().to_run(words.len());
        run.font.weight = gpui::FontWeight(step.weight);
        let system = window.text_system();
        let lines = system.shape_text(words.clone(), step.size, &[run], Some(wide), None);
        lines.is_ok_and(|all| {
            let lines = all.iter().map(|line| line.wrap_boundaries().len() + 1);
            lines.sum::<usize>() <= many
        })
    };
    if fits(words) {
        return words.clone();
    }
    // Far more than fits is not measured word by word.
    let mut less: String = words.chars().take(LONG).collect();
    while let Some((before, _)) = less.trim_end().rsplit_once(char::is_whitespace) {
        less.truncate(before.trim_end().len());
        let said = SharedString::from(format!("{less}…"));
        if fits(&said) {
            return said;
        }
    }
    words.clone()
}

/// No title has more letters than this in its lines.
const LONG: usize = 160;

impl RenderOnce for Stage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (edge, words) = (size::launcher_edge(), size::launcher_words());
        let has_face = self.face.is_some();
        let long = !has_face;
        let step = if self.loud {
            text::display()
        } else {
            text::called()
        };
        let room = size::launcher()
            - edge
            - if has_face {
                edge + size::launcher_face().0 + size::launcher_beside()
            } else {
                words
            };
        let title = (!self.title.is_empty()).then(|| {
            let many = if self.loud { 2 } else { 3 };
            div()
                .step(step)
                .text_color(look.ink.primary)
                // One word can still be longer than all of it.
                .lines(many)
                .child(whole_words(&self.title, step, room, many, window))
        });
        let mut inks =
            std::iter::once(look.ink.secondary).chain(std::iter::repeat(look.ink.tertiary));
        let going = self.going;
        let lines = self.lines.into_iter().filter(|line| !line.is_empty());
        let lines = lines.enumerate().map(|(i, line)| {
            div()
                .flex()
                .items_center()
                .gap(space::s8())
                .step(text::about())
                .text_color(inks.next().unwrap_or(look.ink.tertiary))
                .when(i == 0 && going, |el| {
                    el.child(
                        div()
                            .flex_none()
                            .size(size::waits())
                            .rounded_full()
                            .bg(look.status.good.solid),
                    )
                })
                .child(div().min_w_0().lines(if long { 3 } else { 2 }).child(line))
        });
        let lines: Vec<_> = lines.collect();
        let face = self.face.map(|face| {
            let touch = Touch::new(&"launcher-face".into(), Held::default(), window, cx).part();
            let el = div()
                .id("launcher-face")
                .flex_none()
                .rounded(super::inner())
                .child(face);
            match self.press {
                Some(press) => touch.wire(el, Some(press)).into_any_element(),
                None => el.into_any_element(),
            }
        });
        div()
            .id("launcher-stage")
            .role(Role::Group)
            .aria_label(self.title)
            .relative()
            .flex()
            .flex_none()
            .w_full()
            .h(Self::height())
            .pt(edge)
            .pb(space::s12())
            .pr(edge)
            .pl(if has_face { edge } else { words })
            .gap(size::launcher_beside())
            .children(self.lead.filter(|_| !has_face).map(|lead| {
                div()
                    .absolute()
                    .left(edge)
                    .top(edge + space::s6() + (step.line - size::launcher_lead()) / 2.)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(size::launcher_lead())
                    .child(lead)
            }))
            .children(face)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pt(space::s6())
                    .children(title)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .pt(space::s8())
                            .gap(space::s2())
                            .children(lines),
                    )
                    .children(self.inside)
                    .child(div().flex_1())
                    .child(buttons(self.does, self.more, self.held)),
            )
    }
}

/// The coming days with one of them chosen, and the time where there is one.
#[derive(IntoElement)]
pub struct Days {
    /// "Tue" and "29", and how it is said in full.
    pub days: Vec<[SharedString; 3]>,
    pub chosen: Option<usize>,
    pub time: Option<SharedString>,
    pub press: Changed<usize>,
}

impl RenderOnce for Days {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (wide, high) = size::launcher_day();
        let (chosen, press) = (self.chosen, self.press);
        let days = self.days.into_iter().enumerate();
        let days: Vec<_> = days
            .map(|(i, [name, day, whole])| {
                let on = chosen == Some(i);
                let touch = Touch::new(&("launcher-day", i).into(), Held::default(), window, cx);
                let near = touch.pointer(cx) != crate::parts::Pointer::Away;
                let press = press.clone();
                let el = div()
                    .id(("launcher-day", i))
                    .role(Role::RadioButton)
                    .aria_label(whole)
                    .aria_selected(on)
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .gap(space::s2())
                    .w(wide)
                    .h(high)
                    .rounded(radius::card())
                    .when(on, |el| {
                        el.bg(look.fill.quiet_hover)
                            .lit(radius::card(), look.edge(Relief::Sheet, Reach::Control))
                    })
                    .when(near && !on, |el| el.bg(look.fill.quiet))
                    .child(
                        div()
                            .step(text::small())
                            .text_color(if on {
                                look.ink.secondary
                            } else {
                                look.ink.tertiary
                            })
                            .child(name),
                    )
                    .child(
                        div()
                            .step(text::lead())
                            .figures()
                            .text_color(if on {
                                look.ink.primary
                            } else {
                                look.ink.secondary
                            })
                            .child(day),
                    )
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(radius::card(), &look))
                    });
                touch.wire(
                    el,
                    Some(std::rc::Rc::new(
                        move |window: &mut Window, cx: &mut App| press(i, window, cx),
                    )),
                )
            })
            .collect();
        div()
            .flex()
            .flex_none()
            .w_full()
            .items_center()
            .justify_between()
            .pt(space::s12())
            // The first day begins where the words do.
            .ml(-(wide - text::lead().size * 1.4) / 2. + line::edge())
            .child(div().flex().gap(space::s4()).children(days))
            .children(self.time.map(|time| {
                div()
                    .step(text::display())
                    .figures()
                    .text_color(look.ink.primary)
                    .child(time)
            }))
    }
}
