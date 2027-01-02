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

use super::{
    Button, ButtonKind, Dot, Drawing, Handler, Held, Pointer, Segment, Segmented, Tone, Touch,
    Typed,
};
use crate::material::{edge_layer, focus_ring, Edge, Lit, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook};

/// How wide the column of a place is in this much room.
pub fn column(room: Pixels) -> Pixels {
    size::place().min(room - space::s24() * 2.)
}

/// Places with a second column fold it away at the same width.
pub fn narrow(room: Pixels) -> bool {
    room < size::menu_wide() * 3. + space::s32()
}

pub fn inset(room: Pixels) -> Pixels {
    if narrow(room) {
        space::s16()
    } else {
        space::s32()
    }
}

/// The shared leading edge of places with a toolbar and secondary column.
pub fn content_width(room: Pixels) -> Pixels {
    (room - inset(room) * 2.).min(size::menu_wide() * 5.)
}

pub fn toolbar() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .min_h(size::table_row())
        .gap(space::s8())
}

pub fn title() -> Div {
    div().min_w_0().step(text::heading())
}

pub fn task_back(id: &'static str) -> Button {
    Button::icon(id, Sign::Back, "Task list")
        .kind(ButtonKind::Bare)
        .help_keys("Esc")
}

pub fn split_label(beside: bool) -> &'static str {
    if beside {
        "Show full width"
    } else {
        "Show alongside"
    }
}

pub fn split_button(id: &'static str, beside: bool) -> Button {
    Button::icon(
        id,
        if beside { Sign::Open } else { Sign::Split },
        split_label(beside),
    )
    .kind(ButtonKind::Bare)
}

pub fn period(
    id: &'static str,
    week: bool,
    switch: impl Fn(&mut Window, &mut App) + 'static,
) -> Segmented {
    Segmented::new(
        id,
        "Period",
        vec![Segment::new("Day"), Segment::new("Week")],
        usize::from(week),
    )
    .on_change(move |index, window, cx| {
        if index != usize::from(week) {
            switch(window, cx);
        }
    })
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
        toolbar()
            .px(space::s12())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(space::s2())
                    .child(
                        title()
                            .id("place-name")
                            .role(Role::Heading)
                            .aria_label(self.name.clone())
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
    quiet: bool,
}

impl Compose {
    pub fn new(state: &Entity<InputState>, name: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            name: name.into(),
            sign: Sign::Add,
            end: Vec::new(),
            quiet: false,
        }
    }
    /// On the window's own material it is a tone of that, not a sheet of paper.
    pub fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }
    /// What the line does, when it adds nothing.
    pub fn sign(mut self, sign: Sign) -> Self {
        self.sign = sign;
        self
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
        } else if self.quiet {
            Edge::closed(gpui::transparent_black(), line::edge())
        } else {
            warm.edge(level, lit, lit)
        };
        let ground = if self.quiet {
            let on = look.fill.quiet_on;
            warm.tone(look.fill.quiet, on, on)
        } else {
            look.tone.raised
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
            .bg(ground)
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
                        .line_height(text::reading().line)
                        .aria_label(self.name),
                ),
            )
            .children(self.end)
            .map(|el| touch.near(el))
    }
}

/// The head of a group of rows: what they have in common, and how many when
/// that is worth knowing.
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
        let spoken = match self.count {
            0 => self.name.clone(),
            count => format!("{}, {count}", self.name).into(),
        };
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
            .when(self.count > 0, |el| {
                el.child(
                    div()
                        .step(text::caption())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .child(self.count.to_string()),
                )
            })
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
    before_end: Option<AnyElement>,
    signs: Vec<Sign>,
    end: Option<(SharedString, Tone)>,
    actions: Vec<AnyElement>,
    /// Buttons that are always there, because it waits for one of them.
    answers: Vec<AnyElement>,
    cursor: bool,
    ring: bool,
    quiet: bool,
    fresh: bool,
    under: Option<SharedString>,
    face: Option<AnyElement>,
    press: Option<Handler>,
}

/// The height of a row that says a second line under its name.
pub fn tall_row() -> Pixels {
    size::table_row() + space::s6()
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
            before_end: None,
            signs: Vec::new(),
            end: None,
            actions: Vec::new(),
            answers: Vec::new(),
            cursor: false,
            ring: false,
            quiet: false,
            fresh: false,
            under: None,
            face: None,
            press: None,
        }
    }
    /// A second line, which makes it a [`tall_row`].
    pub fn under(mut self, under: impl Into<SharedString>) -> Self {
        self.under = Some(under.into());
        self
    }
    /// A picture of the thing itself, larger than an icon.
    pub fn face(mut self, face: impl IntoElement) -> Self {
        self.face = Some(face.into_any_element());
        self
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
    /// A button about its time, which stays there.
    pub fn before_end(mut self, el: impl IntoElement) -> Self {
        self.before_end = Some(el.into_any_element());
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
pub(super) fn apart(el: Div) -> Div {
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
        let editing = self.editor.is_some();
        let tall = self.under.is_some();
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
        let name = match self.under {
            Some(under) => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(name.flex_none().w_full())
                .child(
                    div()
                        .one_line()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(under),
                ),
            None => name,
        };
        let el = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.spoken.unwrap_or(self.name))
            .aria_selected(self.cursor)
            // The list has the keyboard; a screen reader follows the cursor.
            .when(self.ring && !touch.holds(window), |el| {
                el.aria_active_descendant()
            })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8() + space::s2())
            .h(if tall { tall_row() } else { row() })
            .px(space::s12())
            .rounded(radius::groove())
            .bg(warm.tone(rest, over, look.fill.quiet_pressed))
            .when(editing, |el| {
                el.bg(look.tone.raised).child(edge_layer(
                    radius::groove(),
                    Edge::closed(look.focus.opacity(0.7), line::edge()),
                ))
            })
            .step(text::body())
            .children(self.lead.map(|lead| {
                apart(div())
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(size::icon_m())
                    .child(lead)
            }))
            .children(self.face)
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
            .children(self.before_end.map(|el| apart(div().flex_none()).child(el)))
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

/// A place with nothing in it: what will be here, how it gets here, and what
/// could stand here now, each in its own outline.
#[derive(IntoElement)]
pub struct Empty {
    drawing: Option<Drawing>,
    name: SharedString,
    about: SharedString,
    offers: Vec<AnyElement>,
    action: Option<AnyElement>,
}

impl Empty {
    pub fn new(name: impl Into<SharedString>, about: impl Into<SharedString>) -> Self {
        Self {
            drawing: None,
            name: name.into(),
            about: about.into(),
            offers: Vec::new(),
            action: None,
        }
    }
    /// What is seen here before there is anything.
    pub fn drawing(mut self, drawing: Drawing) -> Self {
        self.drawing = Some(drawing);
        self
    }
    /// What could stand here now.
    pub fn offers(mut self, offers: Vec<AnyElement>) -> Self {
        self.offers = offers;
        self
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
            .map(|el| match self.drawing {
                // A drawing stands in the middle of the place, with the words
                // in its own middle.
                Some(_) => el
                    .size_full()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .text_center()
                    .pb(space::s32()),
                None => el.items_start(),
            })
            .gap(space::s4())
            .px(space::s8())
            .pt(space::s16())
            .step(text::body())
            .children(self.drawing.map(|drawing| {
                div()
                    .max_w_full()
                    .overflow_hidden()
                    .pb(space::s12())
                    .child(drawing)
            }))
            .child(
                div()
                    .step(text::label())
                    .text_color(look.ink.primary)
                    .child(self.name),
            )
            .when(!self.about.is_empty(), |el| {
                el.child(
                    div()
                        // Under a drawing two short lines, not a long one and a
                        // word.
                        .max_w(match self.drawing {
                            Some(_) => size::field_least() - space::s24(),
                            None => size::ask(),
                        })
                        .text_color(look.ink.tertiary)
                        .child(self.about),
                )
            })
            .when(!self.offers.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::s6())
                        .pt(space::s12())
                        .map(|el| match self.drawing {
                            // They stand under the words, not at the far edge.
                            Some(_) => el.w_full().max_w(size::field_least() * 1.2),
                            // As wide as the rows that will stand here.
                            None => el.self_stretch().max_w(size::ask()).mx(-space::s8()),
                        })
                        .children(self.offers),
                )
            })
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
                el.bg(look.tone.raised).child(edge_layer(
                    radius::groove(),
                    Edge::closed(look.focus.opacity(0.7), line::edge()),
                ))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .step(text::reading())
                            .text_color(look.ink.primary)
                            // The line keeps its height, so nothing under it moves.
                            .when(editing, |el| el.h(text::reading().line))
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
