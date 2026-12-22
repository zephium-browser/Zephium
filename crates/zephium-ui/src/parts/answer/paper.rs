//! The smaller things a page is made of: facts to look up, lines that lead
//! somewhere, points and steps, code, a course over time, and what could be
//! done next.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, App, InteractiveElement as _, IntoElement, ParentElement, PathBuilder,
    RenderImage, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{rule, site_mark, words, Hears, Prose, Run, Scale, Trace};
use crate::look::text::mono;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::{Handler, Typed as _};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Depth};

/// What is looked up more than once, each with its name.
#[derive(IntoElement)]
pub struct Facts {
    pub id: u16,
    pub items: Vec<(SharedString, Vec<Run>)>,
    /// How wide they stand. Short ones go two to a line where they can.
    pub width: f32,
    pub trace: Trace,
    pub open: Hears<SharedString>,
    pub scale: Scale,
}

const NAME: f32 = 104.;

impl RenderOnce for Facts {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let hair = rule(&look);
        let names = self
            .items
            .iter()
            .map(|(name, _)| super::wide(name, text::small(), cx))
            .fold(56f32, f32::max)
            .min(NAME)
            .ceil();
        const TWO: f32 = 520.;
        // Two lines at most in half the width.
        const SHORT: usize = 48;
        let short =
            |(_, runs): &(SharedString, Vec<Run>)| Prose::spoken(runs).chars().count() <= SHORT;
        let two = self.width >= TWO && self.items.len() > 3 && self.items.iter().all(short);
        let mut facts = self
            .items
            .into_iter()
            .enumerate()
            .map(|(i, (name, runs))| {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_start()
                    .gap(s.of(space::s12()))
                    .py(s.of(space::s6() + space::s2() / 2.))
                    .border_t(line::edge())
                    .border_color(hair)
                    .child(
                        words(name, text::small(), 2, look.ink.tertiary, s)
                            .flex_none()
                            .w(s.at(names + 1.))
                            .pt(s.of(space::s2()) / 2.),
                    )
                    .child(div().flex_1().min_w_0().child(Prose {
                        id: format!("fact-{}-{i}", self.id).into(),
                        runs,
                        step: text::body(),
                        ink: look.ink.primary,
                        lines: None,
                        trace: self.trace.clone(),
                        open: self.open.clone(),
                        scale: s,
                    }))
            })
            .collect::<Vec<_>>();
        // Down the first column, then down the second.
        let half = if two {
            facts.len().div_ceil(2)
        } else {
            facts.len()
        };
        let second = facts.split_off(half);
        let column = |facts: Vec<gpui::Div>| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .border_b(line::edge())
                .border_color(hair)
                .children(facts)
        };
        div()
            .flex()
            .items_start()
            .gap(s.of(space::s32()))
            .child(column(facts))
            .when(two, |el| el.child(column(second)))
    }
}

/// Something that opens, and why it matters.
#[derive(Clone)]
pub struct Way {
    pub name: SharedString,
    pub detail: Vec<Run>,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub url: SharedString,
}

#[derive(IntoElement)]
pub struct Listing {
    pub id: u16,
    pub items: Vec<Way>,
    pub trace: Trace,
    pub open: Hears<SharedString>,
    pub scale: Scale,
}

impl RenderOnce for Listing {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let hair = rule(&look);
        div().flex().flex_col().mx(-s.of(space::s8())).children(
            self.items.into_iter().enumerate().map(|(i, item)| {
                let (open, key) = (self.open.clone(), self.open.clone());
                let (url, again) = (item.url.clone(), item.url.clone());
                let hover = look.fill.quiet_hover;
                let ring = look.focus;
                let said = Prose::spoken(&item.detail);
                div()
                    .child(
                        div()
                            .mx(s.of(space::s8()))
                            .h(line::edge())
                            .when(i > 0, |el| el.bg(hair)),
                    )
                    .child(
                        div()
                            .id(("way", (self.id as usize) << 8 | i))
                            .role(Role::Link)
                            .aria_label(format!("{}, {said}, {}", item.name, item.site))
                            .tab_index(0)
                            .cursor_pointer()
                            .rounded(s.of(radius::row()))
                            .hover(move |el| el.bg(hover))
                            .focus_visible(move |el| {
                                el.shadow(vec![gpui::BoxShadow {
                                    color: ring,
                                    offset: Default::default(),
                                    blur_radius: gpui::px(0.),
                                    spread_radius: line::focus(),
                                    inset: false,
                                }])
                            })
                            .on_click(move |_, window, cx| open(url.clone(), window, cx))
                            .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                                if e.keystroke.key == "enter" {
                                    cx.stop_propagation();
                                    key(again.clone(), window, cx);
                                }
                            })
                            .px(s.of(space::s8()))
                            .py(s.of(space::s8()))
                            .flex()
                            .items_start()
                            .gap(s.of(space::s12()))
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .h(s.of(text::reading().line))
                                    .child(site_mark(item.icon, &item.site, 16., &look, s)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(s.of(space::s2()))
                                    .child(words(item.name, text::title(), 2, look.ink.primary, s))
                                    .when(!item.detail.is_empty(), |el| {
                                        el.child(Prose {
                                            id: format!("way-{}-{i}", self.id).into(),
                                            runs: item.detail,
                                            step: text::body(),
                                            ink: look.ink.secondary,
                                            lines: Some(4),
                                            trace: self.trace.clone(),
                                            open: self.open.clone(),
                                            scale: s,
                                        })
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .h(s.of(text::reading().line))
                                    .child(
                                        Glyph::new(Sign::Next)
                                            .size(s.of(size::icon_s()))
                                            .color(look.ink.tertiary),
                                    ),
                            ),
                    )
            }),
        )
    }
}

/// What stands before a line.
#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Point,
    /// Its number, where the order counts.
    Step,
    ToDo,
    /// It has been made a task.
    Made,
}

/// Points, steps in their order, or things to do.
#[derive(IntoElement)]
pub struct Lines {
    pub id: u16,
    pub items: Vec<Vec<Run>>,
    pub mark: Mark,
    pub trace: Trace,
    pub open: Hears<SharedString>,
    pub scale: Scale,
}

impl RenderOnce for Lines {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let step = text::reading();
        let wide = match self.mark {
            Mark::Point => 14.,
            Mark::Step => 22.,
            Mark::ToDo | Mark::Made => 28.,
        };
        let ring = size::icon_m();
        div().flex().flex_col().gap(s.of(space::s8())).children(
            self.items.into_iter().enumerate().map(|(i, runs)| {
                let mark = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .w(s.at(wide))
                    .h(s.of(step.line));
                let mark = match self.mark {
                    Mark::Step => mark.child(
                        words((i + 1).to_string(), text::label(), 1, look.ink.tertiary, s)
                            .figures(),
                    ),
                    Mark::Point => {
                        let dot = s.of(line::dot());
                        mark.child(div().size(dot * 2.).rounded_full().bg(look.ink.tertiary))
                    }
                    Mark::ToDo => mark.child(
                        div()
                            .size(s.of(ring))
                            .rounded_full()
                            .border(s.of(line::link()))
                            .border_color(look.check_line()),
                    ),
                    Mark::Made => mark.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(s.of(ring))
                            .rounded_full()
                            .bg(look.status.good.wash)
                            .child(
                                Glyph::new(Sign::Tick)
                                    .size(s.of(size::key_sign()))
                                    .color(look.status.good.text),
                            ),
                    ),
                };
                div()
                    .flex()
                    .items_start()
                    .child(mark)
                    .child(div().flex_1().min_w_0().child(Prose {
                        id: format!("line-{}-{i}", self.id).into(),
                        runs,
                        step,
                        ink: look.ink.primary,
                        lines: None,
                        trace: self.trace.clone(),
                        open: self.open.clone(),
                        scale: s,
                    }))
            }),
        )
    }
}

/// Code as it is typed, with one press to take it along.
#[derive(IntoElement)]
pub struct Snippet {
    pub id: u16,
    pub language: SharedString,
    pub words: SharedString,
    pub scale: Scale,
}

impl RenderOnce for Snippet {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let step = s.step(text::body());
        let code = self.words.clone();
        let copy: Handler = std::rc::Rc::new(move |_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(code.to_string()));
        });
        div()
            .rounded(s.of(radius::row()))
            .bg(look.fill.quiet)
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl(s.of(space::s16()))
                    .pr(s.of(space::s6()))
                    .pt(s.of(space::s6()))
                    .child(words(self.language, text::small(), 1, look.ink.tertiary, s))
                    .child(super::Act::new("Copy", copy).sign(Sign::Copy).bare().draw(
                        ("copy", self.id as usize),
                        &look,
                        s,
                    )),
            )
            .child(
                div()
                    .id(("code", self.id as usize))
                    .overflow_x_scroll()
                    .px(s.of(space::s16()))
                    .pb(s.of(space::s12()))
                    .font_family(mono())
                    .text_size(step.size)
                    .line_height(step.line)
                    .text_color(look.ink.primary)
                    .children(self.words.lines().map(|line| {
                        div()
                            .whitespace_nowrap()
                            .min_h(step.line)
                            .child(line.to_owned())
                    })),
            )
    }
}

/// What could be done now, each one press away.
#[derive(IntoElement)]
pub struct Onward {
    pub id: u16,
    pub items: Vec<(SharedString, Handler)>,
    pub scale: Scale,
}

impl RenderOnce for Onward {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        div().flex().flex_wrap().gap(s.of(space::s8())).children(
            self.items
                .into_iter()
                .enumerate()
                .map(|(i, (name, press))| {
                    let key = press.clone();
                    let round = s.of(size::control_s() + space::s8()) / 2.;
                    let hover = look.fill.quiet_hover;
                    div()
                        .id(("onward", (self.id as usize) << 8 | i))
                        .role(Role::Button)
                        .aria_label(name.clone())
                        .tab_index(0)
                        .cursor_pointer()
                        .relative()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .max_w_full()
                        .h(round * 2.)
                        .px(s.of(space::s16()))
                        .rounded(round)
                        .bg(look.fill.rest)
                        .shadow(look.shadow(Depth::Control))
                        .hover(move |el| el.bg(hover))
                        .on_click(move |_, window, cx| press(window, cx))
                        .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                            if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                                cx.stop_propagation();
                                key(window, cx);
                            }
                        })
                        .child(words(name, text::label(), 1, look.ink.primary, s))
                        .lit(round, look.edge(Relief::Raised, Reach::Control))
                }),
        )
    }
}

/// Amounts one after another, as a line with its values on it.
#[derive(IntoElement)]
pub struct Course {
    pub id: u16,
    /// When, the amount as it is read, and the amount.
    pub points: Vec<(SharedString, SharedString, f32)>,
    pub unit: SharedString,
    pub scale: Scale,
}

/// Where each amount stands from 0 to 1. Amounts named by a measure, such as
/// 100 km and 160 km, stand as far apart as those are.
fn along(names: &[&str]) -> Vec<f32> {
    let many = names.len().max(1) as f32;
    let even = || {
        let place = |i| (i as f32 + 0.5) / many;
        (0..names.len()).map(place).collect::<Vec<f32>>()
    };
    let measure = |name: &str| {
        let end =
            name.find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ',' | ' ' | '\u{a0}'))?;
        let (number, unit) = name.split_at(end);
        let number: String = number.chars().filter(char::is_ascii_digit).collect();
        Some((number.parse::<f32>().ok()?, unit.trim().to_owned()))
    };
    let Some(read) = names.iter().map(|n| measure(n)).collect::<Option<Vec<_>>>() else {
        return even();
    };
    let (Some(first), Some(last)) = (read.first(), read.last()) else {
        return even();
    };
    let grows = read.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 == w[1].1);
    if !grows {
        return even();
    }
    let edge = (0.5 / many).min(0.12);
    let place = |at: f32| edge + (at - first.0) / (last.0 - first.0) * (1. - 2. * edge);
    let places: Vec<f32> = read.iter().map(|r| place(r.0)).collect();
    // Names that would run into each other stand evenly instead.
    match nearest(&places) < 0.7 / many {
        true => even(),
        false => places,
    }
}

/// The least room between two of them.
fn nearest(places: &[f32]) -> f32 {
    let gaps = places.windows(2).map(|w| w[1] - w[0]);
    gaps.fold(1. / places.len().max(1) as f32, f32::min)
}

const HIGH: f32 = 148.;
const MOST: usize = 9;

impl RenderOnce for Course {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let many = self.points.len();
        let values: Vec<f32> = self.points.iter().map(|p| p.2).collect();
        let low = values.iter().copied().fold(f32::MAX, f32::min);
        let high = values.iter().copied().fold(f32::MIN, f32::max);
        let span = (high - low).max(f32::EPSILON);
        // The line keeps clear of the words above it and the names under it.
        let up = move |v: f32| 0.24 + (1. - (v - low) / span) * 0.6;
        let names: Vec<&str> = self.points.iter().map(|p| p.0.as_ref()).collect();
        let places = along(&names);
        let each = nearest(&places);
        let (ink, ground) = (look.ink.primary, look.tone.raised);
        let guide = rule(&look);
        let middles = places.clone();
        let drawn = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let at = |i: usize, v: f32| {
                    point(
                        bounds.left() + bounds.size.width * middles[i],
                        bounds.top() + bounds.size.height * up(v),
                    )
                };
                let mut path = PathBuilder::stroke(line::link());
                for (i, v) in values.iter().enumerate() {
                    match i {
                        0 => path.move_to(at(i, *v)),
                        _ => path.line_to(at(i, *v)),
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, ink);
                }
                let r = s.of(line::dot()) * 1.4;
                for (i, v) in values.iter().enumerate().filter(|_| many <= MOST) {
                    let c = at(i, *v);
                    let dot =
                        |r| gpui::Bounds::new(point(c.x - r, c.y - r), gpui::size(r * 2., r * 2.));
                    window.paint_quad(gpui::fill(dot(r * 1.8), ground).corner_radii(r * 1.8));
                    window.paint_quad(gpui::fill(dot(r), ink).corner_radii(r));
                }
            },
        )
        .absolute()
        .inset_0();
        // Of many values only the first, the last and the ends are told.
        let tells =
            |i: usize, v: f32| many <= MOST || i == 0 || i + 1 == many || v == low || v == high;
        let columns = self.points.iter().enumerate().map(|(i, (name, value, v))| {
            let told = tells(i, *v);
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(gpui::relative(places[i] - each / 2.))
                .w(gpui::relative(each))
                .when(told, |el| {
                    el.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(gpui::relative(up(*v)))
                            .mt(-s.of(text::label().line) - s.of(space::s8()))
                            .flex()
                            .justify_center()
                            .child(
                                words(value.clone(), text::label(), 1, look.ink.primary, s)
                                    .figures(),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(s.of(space::s4()))
                            .flex()
                            .justify_center()
                            .child(words(name.clone(), text::small(), 1, look.ink.tertiary, s)),
                    )
                })
        });
        let columns: Vec<_> = columns.collect();
        div()
            .id(("course", self.id as usize))
            .flex()
            .flex_col()
            .when(!self.unit.is_empty(), |el| {
                el.child(words(self.unit, text::small(), 1, look.ink.tertiary, s))
            })
            .child(
                div()
                    .relative()
                    .h(s.at(HIGH))
                    .border_b(line::edge())
                    .border_color(guide)
                    .child(drawn)
                    .child(div().absolute().inset_0().children(columns)),
            )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn amounts_stand_as_far_apart_as_what_they_were_measured_at() {
        let at = super::along(&["0 km", "100.000 km", "160.000 km"]);
        assert!((at[1] - at[0]) > 1.5 * (at[2] - at[1]));
        let even = |names: &[&str]| {
            let at = super::along(names);
            (at[1] - at[0] - (at[2] - at[1])).abs() < 1e-4
        };
        // Months, mixed measures and names too close to read.
        assert!(even(&["enero", "febrero", "marzo"]));
        assert!(even(&["1 km", "2 mi", "9 km"]));
        assert!(even(&["1 km", "2 km", "900 km"]));
    }
}
