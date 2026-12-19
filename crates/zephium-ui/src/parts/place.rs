//! The pieces of a place that takes the canvas's room: its head, the line new
//! things are written on, the heads of its groups and its rows.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, Div, ElementId, Entity, Focusable as _, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    Styled, Window,
};
use gpui_component::input::{Input, InputState};

use super::{Dot, Handler, Held, Pointer, Progress, Tone, Touch, Typed};
use crate::material::{focus_ring, Edge, Lit, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook};

/// How wide the column of a place is in this much room.
pub fn column(room: Pixels) -> Pixels {
    size::place().min(room - space::s24() * 2.)
}

/// The height of every row and group head, so a long list can be laid out
/// without drawing it.
pub fn row() -> Pixels {
    size::control_l()
}

/// Its name and one line about it.
#[derive(IntoElement)]
pub struct PlaceHead {
    name: SharedString,
    about: Option<SharedString>,
    end: Vec<AnyElement>,
}

impl PlaceHead {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            about: None,
            end: Vec::new(),
        }
    }
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = Some(about.into());
        self
    }
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end.push(end.into_any_element());
        self
    }
}

impl RenderOnce for PlaceHead {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_none()
            .items_end()
            .gap(space::s12())
            .px(space::s12())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(space::s2())
                    .child(
                        div()
                            .id("place-name")
                            .role(Role::Heading)
                            .aria_label(self.name.clone())
                            .step(text::heading())
                            .text_color(look.ink.primary)
                            .child(self.name),
                    )
                    .children(self.about.map(|about| {
                        div()
                            .step(text::body())
                            .text_color(look.ink.tertiary)
                            .child(about)
                    })),
            )
            .children(self.end)
    }
}

/// The line a new thing is written on. What was understood from the words
/// stands at its end.
#[derive(IntoElement)]
pub struct Compose {
    state: Entity<InputState>,
    name: SharedString,
    sign: Sign,
    end: Vec<AnyElement>,
}

impl Compose {
    pub fn new(state: &Entity<InputState>, name: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            name: name.into(),
            sign: Sign::Add,
            end: Vec::new(),
        }
    }
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end.push(end.into_any_element());
        self
    }
}

impl RenderOnce for Compose {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let id = ElementId::from(("compose", self.state.entity_id()));
        let typing = self.state.focus_handle(cx).is_focused(window);
        let touch = Touch::new(&id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let level = look.edge(Relief::Level, Reach::Panel);
        let lit = level.gain(look.edge.hover_gain);
        let edge = if typing {
            Edge::closed(look.focus.opacity(0.7), line::edge())
        } else {
            warm.edge(level, lit, lit)
        };
        let state = self.state.clone();
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8() + space::s2())
            .h(size::table_row())
            .pl(space::s12())
            .pr(space::s8())
            .bg(look.tone.raised)
            .lit(radius::card(), edge)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                state.update(cx, |state, cx| state.focus(window, cx));
            })
            .child(Glyph::new(self.sign).color(if typing {
                look.ink.primary
            } else {
                look.ink.tertiary
            }))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.state)
                        .appearance(false)
                        .px_0()
                        .py_0()
                        .h(text::reading().line)
                        .text_size(text::reading().size)
                        .aria_label(self.name),
                ),
            )
            .children(self.end)
            .map(|el| touch.near(el))
    }
}

/// The head of a group of rows: what they have in common and how many.
#[derive(IntoElement)]
pub struct GroupHead {
    id: ElementId,
    name: SharedString,
    count: usize,
    tone: Tone,
    open: Option<bool>,
    press: Option<Handler>,
}

impl GroupHead {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, count: usize) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            count,
            tone: Tone::Plain,
            open: None,
            press: None,
        }
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    /// It folds away what is under it.
    pub fn folds(mut self, open: bool, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.open = Some(open);
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for GroupHead {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let folds = self.open.is_some();
        let ink = if folds {
            warm.tone(look.ink.secondary, look.ink.primary, look.ink.primary)
        } else {
            look.ink.secondary
        };
        let spoken = SharedString::from(format!("{}, {}", self.name, self.count));
        let line = div()
            .id(self.id)
            .flex()
            .items_center()
            .gap(space::s6())
            .h(size::control_s())
            .pr(space::s4())
            .rounded(radius::row())
            .aria_label(spoken)
            .step(text::label())
            .text_color(ink)
            .when(self.tone != Tone::Plain, |el| el.child(Dot(self.tone)))
            .child(self.name)
            .child(
                div()
                    .step(text::caption())
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(self.count.to_string()),
            )
            .when_some(self.open, |el, open| {
                el.child(
                    Glyph::new(if open { Sign::Down } else { Sign::Next })
                        .size(size::icon_s())
                        .color(look.ink.tertiary),
                )
            })
            .when(folds && touch.shows_focus(window), |el| {
                el.relative().child(focus_ring(radius::row(), &look))
            });
        let line = match (self.open, self.press) {
            (Some(open), press) => touch.wire(line.role(Role::Button).aria_expanded(open), press),
            (None, _) => line.role(Role::Heading),
        };
        // It stands nearer to its own rows than to those above.
        div()
            .flex()
            .flex_none()
            .items_end()
            .h(row())
            .px(space::s12())
            .pb(space::s2())
            .child(line)
    }
}

/// One thing in a place: what it is, where it stands, when, and what can be
/// done with it.
#[derive(IntoElement)]
pub struct PlaceRow {
    id: ElementId,
    name: SharedString,
    spoken: Option<SharedString>,
    lead: Option<AnyElement>,
    detail: Option<SharedString>,
    editor: Option<AnyElement>,
    /// Where it belongs, before its time.
    home: Option<SharedString>,
    signs: Vec<Sign>,
    end: Option<(SharedString, Tone)>,
    actions: Vec<AnyElement>,
    /// Buttons that are always there, because it waits for one of them.
    answers: Vec<AnyElement>,
    cursor: bool,
    ring: bool,
    quiet: bool,
    fresh: bool,
    press: Option<Handler>,
}

impl PlaceRow {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            spoken: None,
            lead: None,
            detail: None,
            editor: None,
            home: None,
            signs: Vec::new(),
            end: None,
            actions: Vec::new(),
            answers: Vec::new(),
            cursor: false,
            ring: false,
            quiet: false,
            fresh: false,
            press: None,
        }
    }
    pub fn spoken(mut self, spoken: impl Into<SharedString>) -> Self {
        self.spoken = Some(spoken.into());
        self
    }
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    /// What its name is written in, while it is changed.
    pub fn editor(mut self, editor: impl IntoElement) -> Self {
        self.editor = Some(editor.into_any_element());
        self
    }
    pub fn home(mut self, home: impl Into<SharedString>) -> Self {
        self.home = Some(home.into());
        self
    }
    pub fn sign(mut self, sign: Sign) -> Self {
        self.signs.push(sign);
        self
    }
    /// Its time, at the same place in every row.
    pub fn end(mut self, end: impl Into<SharedString>, tone: Tone) -> Self {
        self.end = Some((end.into(), tone));
        self
    }
    /// What can be done, while the pointer or the keyboard is here.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn answer(mut self, answer: impl IntoElement) -> Self {
        self.answers.push(answer.into_any_element());
        self
    }
    /// The list's place is here, and `ring` when the keyboard brought it.
    pub fn cursor(mut self, cursor: bool, ring: bool) -> Self {
        self.cursor = cursor;
        self.ring = ring;
        self
    }
    /// Over and done with.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }
    /// Nobody has looked at it yet.
    pub fn fresh(mut self) -> Self {
        self.fresh = true;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

/// A part of a row with buttons of its own: a press on them is not one on the
/// row.
fn apart(el: Div) -> Div {
    el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

impl RenderOnce for PlaceRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let warm = touch.warm(window, cx);
        let here = touch.pointer(cx) != Pointer::Away || self.cursor;
        let rest = if self.cursor {
            look.fill.slip
        } else {
            gpui::transparent_black()
        };
        let over = if self.cursor {
            look.fill.slip
        } else {
            look.fill.quiet.opacity(0.6)
        };
        let shown = here && !self.actions.is_empty() && self.editor.is_none();
        let name = match self.editor {
            Some(editor) => div().flex_1().min_w_0().child(editor),
            None => div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(space::s8())
                .child(
                    div()
                        .min_w_0()
                        .one_line()
                        .text_color(if self.quiet {
                            look.ink.tertiary
                        } else {
                            look.ink.primary
                        })
                        .child(self.name.clone()),
                )
                .when(self.fresh, |el| el.child(Dot(Tone::Good)))
                .when_some(self.detail, |el, detail| {
                    // The name keeps its room; the detail gives way first.
                    el.child(
                        div()
                            .flex_1()
                            .flex_basis(size::kept())
                            .min_w_0()
                            .one_line()
                            .text_color(look.ink.tertiary)
                            .child(detail),
                    )
                }),
        };
        let el = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.spoken.unwrap_or(self.name))
            .aria_selected(self.cursor)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8() + space::s2())
            .h(row())
            .px(space::s12())
            .rounded(radius::groove())
            .bg(warm.tone(rest, over, look.fill.quiet_pressed))
            .step(text::body())
            .children(self.lead.map(|lead| {
                apart(div())
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(size::icon_m())
                    .child(lead)
            }))
            .child(name)
            .when(shown, |el| {
                el.child(
                    apart(div())
                        .flex()
                        .flex_none()
                        .gap(space::s2())
                        .children(self.actions),
                )
            })
            .when(!shown, |el| {
                el.when_some(self.home, |el, home| {
                    el.child(
                        div()
                            .flex_none()
                            .max_w(size::kept() * 1.5)
                            .one_line()
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child(home),
                    )
                })
            })
            .children(self.signs.into_iter().map(|sign| {
                Glyph::new(sign)
                    .size(size::icon_s())
                    .color(look.ink.tertiary)
            }))
            .when_some(self.end, |el, (end, tone)| {
                let ink = match tone {
                    Tone::Plain => look.ink.tertiary,
                    Tone::Good => look.status.good.text,
                    Tone::Wait => look.status.wait.text,
                    Tone::Bad => look.status.bad.text,
                };
                el.child(
                    div()
                        .flex_none()
                        .min_w(size::table_row() + space::s12())
                        .text_align(gpui::TextAlign::Right)
                        .step(text::small())
                        .figures()
                        .text_color(ink)
                        .child(end),
                )
            })
            .when(!self.answers.is_empty(), |el| {
                el.child(
                    apart(div())
                        .flex()
                        .flex_none()
                        .gap(space::s6())
                        .children(self.answers),
                )
            })
            .when(self.ring, |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        touch.wire(el, self.press)
    }
}

/// A place with nothing in it: what will be here, and how it gets here.
#[derive(IntoElement)]
pub struct Empty {
    name: SharedString,
    about: SharedString,
    action: Option<AnyElement>,
}

impl Empty {
    pub fn new(name: impl Into<SharedString>, about: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            about: about.into(),
            action: None,
        }
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for Empty {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(space::s4())
            .px(space::s12())
            .pt(space::s16())
            .step(text::body())
            .child(
                div()
                    .step(text::label())
                    .text_color(look.ink.primary)
                    .child(self.name),
            )
            .child(
                div()
                    .max_w(size::ask())
                    .text_color(look.ink.tertiary)
                    .child(self.about),
            )
            .children(
                self.action
                    .map(|action| div().pt(space::s8()).child(action)),
            )
    }
}

/// Something known, as a sentence that may run over several lines, with where
/// it came from under it.
#[derive(IntoElement)]
pub struct FactRow {
    id: ElementId,
    words: SharedString,
    from: Option<SharedString>,
    editor: Option<AnyElement>,
    actions: Vec<AnyElement>,
    answers: Vec<AnyElement>,
    press: Option<Handler>,
}

impl FactRow {
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            words: words.into(),
            from: None,
            editor: None,
            actions: Vec::new(),
            answers: Vec::new(),
            press: None,
        }
    }
    pub fn from(mut self, from: impl Into<SharedString>) -> Self {
        self.from = Some(from.into()).filter(|from: &SharedString| !from.is_empty());
        self
    }
    pub fn editor(mut self, editor: impl IntoElement) -> Self {
        self.editor = Some(editor.into_any_element());
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn answer(mut self, answer: impl IntoElement) -> Self {
        self.answers.push(answer.into_any_element());
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for FactRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let editing = self.editor.is_some();
        // Its buttons hold their room, so the words never move.
        let here = touch.pointer(cx) != Pointer::Away || touch.shows_focus(window);
        let presses = self.press.is_some() && !editing;
        let none = gpui::transparent_black();
        let el = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.words.clone())
            .relative()
            .flex()
            .flex_none()
            .items_start()
            .gap(space::s12())
            .px(space::s12())
            .py(space::s8())
            .rounded(radius::groove())
            .when(presses, |el| {
                el.bg(warm.tone(none, look.fill.quiet.opacity(0.6), look.fill.quiet_pressed))
            })
            .when(editing, |el| {
                el.bg(look.tone.raised)
                    .child(focus_ring(radius::groove(), &look))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .step(text::reading())
                            .text_color(look.ink.primary)
                            .child(match self.editor {
                                Some(editor) => editor,
                                None => self.words.into_any_element(),
                            }),
                    )
                    .children(self.from.map(|from| {
                        div()
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child(from)
                    })),
            )
            .when(!self.actions.is_empty() && !editing, |el| {
                el.child(
                    apart(div())
                        .flex()
                        .flex_none()
                        .gap(space::s2())
                        .opacity(if here { 1. } else { 0. })
                        .children(self.actions),
                )
            })
            .when(!self.answers.is_empty(), |el| {
                el.child(
                    apart(div())
                        .flex()
                        .flex_none()
                        .gap(space::s6())
                        .children(self.answers),
                )
            })
            .when(presses && touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        if presses {
            touch.wire(el, self.press)
        } else {
            touch.near(el)
        }
    }
}

/// A file on its way or here: its name, where it stands and how much of it
/// has come.
#[derive(IntoElement)]
pub struct DownloadRow {
    id: ElementId,
    sign: Sign,
    tone: Tone,
    name: SharedString,
    detail: Option<(SharedString, bool)>,
    part: Option<f32>,
    actions: Vec<AnyElement>,
    answers: Vec<AnyElement>,
}

impl DownloadRow {
    pub fn new(
        id: impl Into<ElementId>,
        sign: Sign,
        tone: Tone,
        name: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            sign,
            tone,
            name: name.into(),
            detail: None,
            part: None,
            actions: Vec::new(),
            answers: Vec::new(),
        }
    }
    /// `whole`: it is a warning, so it runs over as many lines as it needs.
    pub fn detail(mut self, detail: impl Into<SharedString>, whole: bool) -> Self {
        self.detail = Some((detail.into(), whole));
        self
    }
    pub fn part(mut self, part: f32) -> Self {
        self.part = Some(part);
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn answer(mut self, answer: impl IntoElement) -> Self {
        self.answers.push(answer.into_any_element());
        self
    }
}

impl RenderOnce for DownloadRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let ink = match self.tone {
            Tone::Plain => look.ink.secondary,
            Tone::Good => look.status.good.text,
            Tone::Wait => look.status.wait.text,
            Tone::Bad => look.status.bad.text,
        };
        div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.name.clone())
            .flex()
            .flex_none()
            .items_start()
            .gap(space::s8() + space::s2())
            .px(space::s8())
            .py(space::s6())
            .child(
                div()
                    .pt(space::s2() / 2.)
                    .child(Glyph::new(self.sign).color(ink)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .one_line()
                            .step(text::body())
                            .text_color(look.ink.primary)
                            .child(self.name),
                    )
                    .when_some(self.detail, |el, (detail, whole)| {
                        el.child(
                            div()
                                .step(text::small())
                                .figures()
                                .text_color(look.ink.tertiary)
                                .when(!whole, |el| el.one_line())
                                .child(detail),
                        )
                    })
                    .when_some(self.part, |el, part| {
                        el.child(div().pt(space::s6()).child(Progress::new(part)))
                    })
                    .when(!self.answers.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(space::s4())
                                .pt(space::s6())
                                .children(self.answers),
                        )
                    }),
            )
            .children(self.actions)
    }
}
