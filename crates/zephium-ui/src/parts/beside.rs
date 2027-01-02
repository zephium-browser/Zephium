//! What stands in the card beside the page. Every tool there has the same
//! first line, one line to look for something in, groups, and rows that may
//! say a second thing under their name. The same rows stand in the middle of
//! the window where there is little room for more.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, img, point, size as area, AnyElement, App, Bounds, Div, ElementId, Entity,
    Focusable as _, HighlightStyle, Hsla, InteractiveElement, IntoElement, MouseButton, ObjectFit,
    ParentElement, Pixels, RenderImage, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, StyledText, Window,
};
use gpui_component::input::{Input, InputState};

use super::name::with_ending;
use super::slide::slide;
use super::{Changed, Dot, Handler, Held, Pointer, Tone, Touch, Typed as _};
use crate::material::{edge_layer, focus_ring, Branch, Edge, Lit as _, Outline, Reach, Relief};
use crate::movement::{Opening, Slab};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook as _, Depth, Look};

/// The first line: the name of the tool, or the way back from what is open
/// in it, and what can be done with all of it.
#[derive(IntoElement)]
pub struct Top {
    name: SharedString,
    head: Option<AnyElement>,
    back: Option<Handler>,
    end: Vec<AnyElement>,
    /// The room of the window's own buttons.
    inset: Pixels,
    large: bool,
}

impl Top {
    pub fn new(name: impl Into<SharedString>, inset: Pixels) -> Self {
        Self {
            name: name.into(),
            head: None,
            back: None,
            end: Vec::new(),
            inset,
            large: false,
        }
    }
    /// As the head of all that is in the middle of the window.
    pub fn large(mut self, large: bool) -> Self {
        self.large = large;
        self
    }
    /// Something else than a name, where there is room for more.
    pub fn head(mut self, head: impl IntoElement) -> Self {
        self.head = Some(head.into_any_element());
        self
    }
    /// Its name is where one came from, and a press goes there.
    pub fn back(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.back = Some(Rc::new(press));
        self
    }
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end.push(end.into_any_element());
        self
    }
}

impl RenderOnce for Top {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let name = match self.back {
            None => div()
                .flex_1()
                .min_w_0()
                .one_line()
                .step(if self.large {
                    text::heading()
                } else {
                    text::title()
                })
                .text_color(look.ink.primary)
                .child(self.name)
                .into_any_element(),
            Some(back) => {
                let id = ElementId::from("beside-back");
                let touch = Touch::new(&id, Held::default(), window, cx);
                let warm = touch.warm(window, cx);
                let rest = gpui::transparent_black();
                let way = div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(format!("Back to {}", self.name))
                    .relative()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(space::s4())
                    .h(size::control_s())
                    .ml(-space::s6())
                    .pl(space::s2())
                    .pr(space::s8())
                    .rounded(radius::row())
                    .bg(warm.tone(rest, look.fill.quiet, look.fill.quiet_pressed))
                    .step(text::label())
                    .text_color(look.ink.secondary)
                    .child(
                        Glyph::new(Sign::Previous)
                            .size(size::icon_m())
                            .color(look.ink.tertiary),
                    )
                    .child(div().min_w_0().one_line().child(self.name))
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(radius::row(), &look))
                    });
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .child(touch.wire(way, Some(back)))
                    .into_any_element()
            }
        };
        let name = self.head.unwrap_or(name);
        super::place::toolbar()
            .min_h(size::field_bar())
            .pl(space::s8())
            .ml(self.inset)
            .gap(space::s2())
            .child(name)
            .children(self.end)
    }
}

/// The one line of a tool: where something is looked for.
#[derive(IntoElement)]
pub struct Find {
    state: Entity<InputState>,
    name: SharedString,
    sign: Sign,
    end: Vec<AnyElement>,
}

impl Find {
    pub fn new(state: &Entity<InputState>, name: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            name: name.into(),
            sign: Sign::Search,
            end: Vec::new(),
        }
    }
    pub fn sign(mut self, sign: Sign) -> Self {
        self.sign = sign;
        self
    }
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end.push(end.into_any_element());
        self
    }
}

impl RenderOnce for Find {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let id = ElementId::from(("find-beside", self.state.entity_id()));
        let typing = self.state.focus_handle(cx).is_focused(window);
        let touch = Touch::new(&id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let on = look.fill.quiet_on;
        let ink = if typing {
            look.focus.opacity(0.7)
        } else {
            gpui::transparent_black()
        };
        let state = self.state.clone();
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(size::control_l())
            .pl(space::s12())
            .pr(space::s6())
            .bg(warm.tone(look.fill.quiet, on, on))
            .lit(radius::groove(), Edge::closed(ink, line::edge()))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                state.update(cx, |state, cx| state.focus(window, cx));
            })
            .child(Glyph::new(self.sign).size(size::icon_s()).color(if typing {
                look.ink.secondary
            } else {
                look.ink.tertiary
            }))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.state)
                        .appearance(false)
                        .px_0()
                        .py_0()
                        .h(text::body().line)
                        .text_size(text::body().size)
                        .line_height(text::body().line)
                        .aria_label(self.name),
                ),
            )
            .children(self.end)
            .map(|el| touch.near(el))
    }
}

/// The head of a group, and what can be done with all of it.
pub fn part(
    name: impl Into<SharedString>,
    count: usize,
    end: Option<AnyElement>,
    look: &Look,
) -> Div {
    let name = name.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s6())
        .h(part_height())
        .pt(space::s8())
        .px(space::s8())
        .step(text::label())
        .text_color(look.ink.secondary)
        .child(div().min_w_0().one_line().child(name))
        .when(count > 0, |el| {
            el.child(
                div()
                    .step(text::caption())
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(count.to_string()),
            )
        })
        .child(div().flex_1())
        .children(end)
}

pub fn part_height() -> Pixels {
    size::control_m() + space::s8()
}

/// The words under a name, with those that were looked for marked.
#[derive(Clone, Default)]
pub struct Said {
    words: SharedString,
    marks: Vec<Range<usize>>,
    ink: Option<Hsla>,
    lines: usize,
}

impl Said {
    pub fn new(words: impl Into<SharedString>) -> Self {
        Self {
            words: words.into(),
            marks: Vec::new(),
            ink: None,
            lines: 1,
        }
    }
    pub fn marks(mut self, marks: Vec<Range<usize>>) -> Self {
        self.marks = marks;
        self
    }
    pub fn ink(mut self, ink: Hsla) -> Self {
        self.ink = Some(ink);
        self
    }
    /// With this said at its end.
    pub fn and(mut self, last: impl std::fmt::Display) -> Self {
        self.words = format!("{}, {last}", self.words).into();
        self
    }
    /// It may run on over so many lines.
    pub fn lines(mut self, lines: usize) -> Self {
        self.lines = lines;
        self
    }
}

impl From<SharedString> for Said {
    fn from(words: SharedString) -> Self {
        Self::new(words)
    }
}
impl From<String> for Said {
    fn from(words: String) -> Self {
        Self::new(words)
    }
}

impl Said {
    pub(super) fn draw(self, look: &Look) -> Div {
        let said = div()
            .min_w_0()
            .lines(self.lines)
            .step(text::small())
            .figures()
            .text_color(self.ink.unwrap_or(look.ink.tertiary));
        if self.marks.is_empty() {
            return said.child(self.words);
        }
        let marked = HighlightStyle {
            color: Some(look.ink.primary),
            background_color: Some(look.marked),
            ..Default::default()
        };
        let marks: Vec<_> = self.marks.into_iter().map(|at| (at, marked)).collect();
        said.child(StyledText::new(self.words).with_highlights(marks))
    }
}

/// One thing in a tool.
#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    name: SharedString,
    marks: Vec<Range<usize>>,
    spoken: Option<SharedString>,
    /// It hangs on the row above, and whether it is the last that does.
    hangs: Option<bool>,
    lead: Option<AnyElement>,
    face: Option<AnyElement>,
    under: Option<Said>,
    end: Option<(SharedString, Tone)>,
    does: Option<AnyElement>,
    answers: Vec<AnyElement>,
    below: Option<AnyElement>,
    editor: Option<AnyElement>,
    lines: usize,
    keeps_ending: bool,
    cursor: bool,
    ring: bool,
    quiet: bool,
    fresh: bool,
    press: Option<Handler>,
}

impl Row {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            marks: Vec::new(),
            spoken: None,
            hangs: None,
            lead: None,
            face: None,
            under: None,
            end: None,
            does: None,
            answers: Vec::new(),
            below: None,
            editor: None,
            lines: 1,
            keeps_ending: false,
            cursor: false,
            ring: false,
            quiet: false,
            fresh: false,
            press: None,
        }
    }
    pub fn marks(mut self, marks: Vec<Range<usize>>) -> Self {
        self.marks = marks;
        self
    }
    pub fn spoken(mut self, spoken: impl Into<SharedString>) -> Self {
        self.spoken = Some(spoken.into());
        self
    }
    pub fn hangs(mut self, last: bool) -> Self {
        self.hangs = Some(last);
        self
    }
    /// A sign of the size of one.
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    /// A picture of the thing itself.
    pub fn face(mut self, face: impl IntoElement) -> Self {
        self.face = Some(face.into_any_element());
        self
    }
    pub fn under(mut self, said: impl Into<Said>) -> Self {
        self.under = Some(said.into());
        self
    }
    pub fn end(mut self, end: impl Into<SharedString>, tone: Tone) -> Self {
        self.end = Some((end.into(), tone));
        self
    }
    /// What can be done with it, where its end is while the pointer is away.
    /// It has its room from the start, so the name stays as it is. Over a picture
    /// it needs none.
    pub fn does(mut self, does: impl IntoElement) -> Self {
        self.does = Some(does.into_any_element());
        self
    }
    /// Buttons that are always there, because it waits for one of them.
    pub fn answer(mut self, answer: impl IntoElement) -> Self {
        self.answers.push(answer.into_any_element());
        self
    }
    /// What goes on in it, over its whole width.
    pub fn below(mut self, below: impl IntoElement) -> Self {
        self.below = Some(below.into_any_element());
        self
    }
    /// What its name is written in, while it is changed.
    pub fn editor(mut self, editor: impl IntoElement) -> Self {
        self.editor = Some(editor.into_any_element());
        self
    }
    /// Its name may run on over so many lines.
    pub fn lines(mut self, lines: usize) -> Self {
        self.lines = lines;
        self
    }
    /// Its name is a file's, and its ending stays in sight.
    pub fn keeps_ending(mut self) -> Self {
        self.keeps_ending = true;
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

/// How a row hangs on the one above it, as the tabs of a group do.
fn hangs(last: bool, look: &Look) -> impl IntoElement {
    let ink = look.stem;
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            Branch {
                x: bounds.left() + size::icon_m() / 2.,
                top: bounds.top(),
                middle: bounds.center().y,
                to: bounds.right(),
                bend: space::s8(),
                width: line::edge(),
                above: ink,
                branch: ink,
                below: (!last).then_some((ink, bounds.bottom())),
            }
            .paint(window)
        },
    )
    .flex_none()
    .w(size::icon_m())
    .h_full()
}

impl RenderOnce for Row {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let warm = touch.warm(window, cx);
        let here = touch.pointer(cx) != Pointer::Away || self.cursor;
        let editing = self.editor.is_some();
        let (rest, over) = if self.cursor {
            (look.fill.slip, look.fill.slip)
        } else {
            (gpui::transparent_black(), look.fill.quiet)
        };
        let more = self.face.is_some() || self.below.is_some();
        let tall = more || self.under.is_some() || self.lines > 1;
        let corner = if tall {
            radius::groove()
        } else {
            radius::row()
        };
        let ink = if self.quiet {
            look.ink.tertiary
        } else if self.hangs.is_some() {
            look.ink.name
        } else {
            look.ink.primary
        };
        let name = match self.editor {
            Some(editor) => div().min_w_0().child(editor),
            None => {
                let marked = HighlightStyle {
                    color: Some(look.ink.primary),
                    background_color: Some(look.marked),
                    ..Default::default()
                };
                let marks = self.marks.into_iter().map(|at| (at, marked));
                let words = StyledText::new(self.name.clone()).with_highlights(marks);
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(space::s6())
                    .child(match self.keeps_ending {
                        true => with_ending(self.name.clone()).text_color(ink),
                        false => div()
                            .min_w_0()
                            .lines(self.lines)
                            .text_color(ink)
                            .child(words),
                    })
                    .when(self.fresh, |el| el.child(Dot(Tone::Good)))
            }
        };
        let name = div()
            .flex_1()
            .min_w_0()
            .child(name)
            .children(self.under.map(|said| said.draw(&look)));
        let shown = here && self.does.is_some() && !editing;
        let mut does = self.does;
        // What is done with a thing that has a picture lies on the picture,
        // as on a tile, and the words keep the whole width.
        let face = self.face.map(|face| {
            let over = does.take().filter(|_| shown).map(|does| {
                super::place::apart(div())
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .bg(look.tone.overlay)
                            .rounded(radius::row())
                            .shadow(look.shadow(Depth::Control))
                            .child(does),
                    )
            });
            div().relative().flex_none().child(face).children(over)
        });
        let slot = (does.is_some() || self.end.is_some()).then(|| {
            let end = self.end.map(|(end, tone)| {
                let ink = match tone {
                    Tone::Plain => look.ink.tertiary,
                    Tone::Good => look.status.good.text,
                    Tone::Wait => look.status.wait.text,
                    Tone::Bad => look.status.bad.text,
                };
                div()
                    .step(text::small())
                    .figures()
                    .text_color(ink)
                    // It keeps its room under what can be done.
                    .when(shown && does.is_some(), |el| el.opacity(0.))
                    .child(end)
            });
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_end()
                .h(size::control_s())
                // Beside words of several lines it stands at the first.
                .when(tall && face.is_none(), |el| {
                    el.self_start().h(text::body().line)
                })
                .when(does.is_some(), |el| el.min_w(size::control_s()))
                .children(end)
                .children(does.take().filter(|_| shown).map(|does| {
                    super::place::apart(div())
                        .absolute()
                        .right_0()
                        .top_0()
                        .child(does)
                }))
        });
        let answers = (!self.answers.is_empty()).then(|| {
            super::place::apart(div())
                .flex()
                .flex_none()
                .gap(space::s6())
                .children(self.answers)
        });
        let hanging = self.hangs.is_some();
        let lead = self.lead.map(|lead| {
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(if hanging {
                    size::icon_s()
                } else {
                    size::icon_m()
                })
                // Beside words of several lines it stands at the first.
                .when(self.lines > 1 || tall, |el| {
                    el.self_start().h(text::body().line).items_center()
                })
                .child(lead)
        });
        let words = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(match face {
                Some(_) => space::s8() + space::s2(),
                None if hanging => space::s6(),
                None => space::s8(),
            })
            .when(hanging, |el| el.h_full())
            .children(self.hangs.map(|last| hangs(last, &look)))
            .children(lead)
            .children(face)
            .child(name)
            .children(slot)
            .children(answers);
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
            .flex_col()
            .w_full()
            .justify_center()
            .gap(space::s8())
            .px(space::s8())
            .map(|el| match (tall, hanging) {
                (true, _) => el.min_h(size::control_l() + space::s8()).py(space::s4()),
                (_, true) => el.h(size::row() - space::s2()),
                _ => el.h(size::row()),
            })
            .rounded(corner)
            .bg(warm.tone(rest, over, look.fill.quiet_pressed))
            .when(editing, |el| {
                let edge = Edge::closed(look.focus.opacity(0.7), line::edge());
                el.bg(look.tone.raised).child(edge_layer(corner, edge))
            })
            .step(text::body())
            .child(words)
            .children(self.below)
            .when(self.ring, |el| el.child(focus_ring(corner, &look)));
        touch.wire(el, self.press)
    }
}

/// A picture in its place, cut from the top. The site's own mark on a calm
/// ground stands for a page that shows nothing of itself.
pub fn thumb(
    picture: Option<Arc<RenderImage>>,
    mark: AnyElement,
    (wide, high): (Pixels, Pixels),
    round: Pixels,
    look: &Look,
) -> Div {
    let shown = match picture {
        // Its own shape never counts, only that of its place.
        Some(picture) => div().absolute().inset_0().child(
            img(picture)
                .w(wide)
                .h(high)
                .aspect_ratio(wide / high)
                .object_fit(ObjectFit::Cover)
                .rounded(round),
        ),
        None => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(mark),
    };
    div()
        .relative()
        .flex_none()
        .w(wide)
        .h(high)
        .rounded(round)
        .bg(look.fill.quiet)
        .child(shown)
        .child(edge_layer(round, look.edge(Relief::Level, Reach::Control)))
}

/// How large a page's picture is in a row.
pub fn thumb_size() -> (Pixels, Pixels) {
    (size::menu_about() + space::s8(), size::control_l())
}

/// Pages that lie on each other, the first on top. As many as there are, up
/// to three.
pub fn pile(top: Vec<(Option<Arc<RenderImage>>, AnyElement)>, look: &Look) -> Div {
    let step = space::s4();
    // Together as wide as the picture of one page.
    let (wide, high) = (thumb_size().0 - step * 2., size::control_m());
    let all = top.len();
    let mut pages: Vec<_> = top
        .into_iter()
        .enumerate()
        .map(|(i, (picture, mark))| {
            let back = i as f32;
            div()
                .absolute()
                .left(step * back)
                .bottom(step * back / 2.)
                .rounded(radius::mark())
                .bg(look.tone.raised)
                .shadow(look.shadow(Depth::Control))
                .child(
                    thumb(picture, mark, (wide, high), radius::mark(), look)
                        .opacity(1. - back * 0.35),
                )
        })
        .collect();
    pages.reverse();
    div()
        .relative()
        .flex()
        .flex_none()
        .items_end()
        .w(wide + step * 2.)
        .h(high + step)
        .when(all == 0, |el| {
            el.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(wide)
                    .h(high)
                    .rounded(radius::mark())
                    .bg(look.fill.quiet)
                    .child(
                        Glyph::new(Sign::Folder)
                            .size(size::icon_s())
                            .color(look.ink.tertiary),
                    ),
            )
        })
        .children(pages)
}

/// One day of a strip.
#[derive(Clone)]
pub struct Day {
    /// What tells it apart, given back when it is picked.
    pub key: i32,
    pub letter: SharedString,
    pub number: u8,
    pub spoken: SharedString,
    /// How full it is, up to three.
    pub full: u8,
    pub today: bool,
}

/// Seven days beside each other. One presses a day, or lets something go on
/// it.
#[derive(IntoElement)]
pub struct Days {
    id: ElementId,
    days: Vec<Day>,
    chosen: Option<i32>,
    /// Something is held over it.
    over: Option<i32>,
    pick: Changed<i32>,
}

impl Days {
    pub fn new(
        id: impl Into<ElementId>,
        days: Vec<Day>,
        chosen: Option<i32>,
        pick: impl Fn(i32, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            days,
            chosen,
            over: None,
            pick: Rc::new(pick),
        }
    }
    pub fn over(mut self, over: Option<i32>) -> Self {
        self.over = over;
        self
    }
    pub fn height() -> Pixels {
        text::caption().line + text::label().line + space::s4() * 2. + space::s6() * 2.
    }
}

impl RenderOnce for Days {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.days.len().max(1);
        let on = self.over.or(self.chosen);
        let at = self.days.iter().position(|day| Some(day.key) == on);
        let slab = window.use_keyed_state((self.id.clone(), "slab"), cx, |_, _| None::<Slab>);
        let held = self.over.is_some();
        let plate = canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, _, window, cx| {
                let Some(at) = at else {
                    slab.update(cx, |slab, _| *slab = None);
                    return;
                };
                let each = bounds.size.width / count as f32;
                // It goes from day to day, and not where only the strip grows.
                let unit = size::control_l();
                let slab = slide(&slab, unit * at as f32, unit, window, cx);
                let grown = each / unit;
                let look = cx.look();
                let place = Bounds::new(
                    point(bounds.left() + slab.left() * grown, bounds.top()),
                    area(slab.width() * grown, bounds.size.height),
                );
                let tone = if held {
                    look.focus.opacity(0.18)
                } else {
                    look.fill.quiet_on
                };
                window.paint_quad(fill(place, tone).corner_radii(radius::groove()));
                let edge = look.edge(Relief::Sheet, Reach::Control).turned(slab.lean());
                Outline::rounded(place, radius::groove()).paint(&edge, window);
            },
        )
        .absolute()
        .inset_0();
        let pick = self.pick;
        let id = self.id.clone();
        let days = self.days.into_iter().map(move |day| {
            let id = ElementId::from((id.clone(), day.key.to_string()));
            let touch = Touch::new(&id, Held::default(), window, cx);
            let warm = touch.warm(window, cx);
            let look = cx.look();
            let chosen = Some(day.key) == on;
            let rest = gpui::transparent_black();
            let quiet = if chosen {
                look.ink.primary
            } else {
                look.ink.secondary
            };
            let press = pick.clone();
            let dot = space::s4() - space::s2() / 2.;
            let el = div()
                .id(id)
                .role(Role::Button)
                .aria_label(day.spoken)
                .aria_selected(chosen)
                .relative()
                .flex()
                .flex_1()
                .flex_col()
                .items_center()
                .gap(space::s2())
                .py(space::s6())
                .rounded(radius::groove())
                .when(!chosen, |el| {
                    el.bg(warm.tone(rest, look.fill.quiet, look.fill.quiet_pressed))
                })
                .child(
                    div()
                        .step(text::caption())
                        .text_color(look.ink.tertiary)
                        .child(day.letter),
                )
                .child(
                    div()
                        .step(text::label())
                        .figures()
                        .text_color(if day.today && !chosen {
                            look.ink.primary
                        } else {
                            quiet
                        })
                        .child(day.number.to_string()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s2())
                        .h(space::s4())
                        .children((0..day.full.min(3)).map(|_| {
                            div().size(dot).rounded_full().bg(if chosen {
                                look.ink.secondary
                            } else {
                                look.ink.tertiary
                            })
                        })),
                )
                .when(touch.shows_focus(window), |el| {
                    el.child(focus_ring(radius::groove(), &look))
                });
            touch
                .wire(el, Some(Rc::new(move |w, cx| press(day.key, w, cx))))
                .into_any_element()
        });
        let days: Vec<_> = days.collect();
        div()
            .relative()
            .flex()
            .flex_none()
            .h(Self::height())
            .child(plate)
            .children(days)
    }
}

/// The colour a list is told by.
pub fn dot(ink: Hsla) -> Div {
    div()
        .flex_none()
        .size(size::waits())
        .rounded(size::waits() / 2.)
        .bg(ink)
}

/// The room between the edge of a card and what stands in it.
pub fn pad() -> Pixels {
    space::s8()
}

/// What stands under the first line. Something opened in it comes from the
/// right and what was left comes back from the left, a short way.
#[derive(IntoElement)]
pub struct Turned {
    id: ElementId,
    /// Which one is shown, and how deep it lies.
    at: (u64, usize),
    child: AnyElement,
}

impl Turned {
    pub fn new(id: impl Into<ElementId>, at: (u64, usize), child: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            at,
            child: child.into_any_element(),
        }
    }
}

impl RenderOnce for Turned {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (at, reduce) = (self.at, cx.look().reduce_motion);
        let now = cx.background_executor().now();
        let state =
            window.use_keyed_state(self.id, cx, |_, _| (at, 1_f32, Opening::field().opened()));
        let (from, part, moving) = state.update(cx, |(shown, from, opening), _| {
            if shown.0 != at.0 {
                *from = if at.1 < shown.1 { -1. } else { 1. };
                *shown = at;
                opening.jump(false);
                opening.turn(true, reduce);
            }
            let moving = opening.step(now);
            (*from, opening.part(), moving)
        });
        if moving {
            window.request_animation_frame();
        }
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .when(moving, |el| {
                el.left(space::s24() * from * (1. - part))
                    .opacity(0.3 + 0.7 * part)
            })
            .child(self.child)
    }
}
