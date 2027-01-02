use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, App, Bounds, ContentMask, ElementId, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, Point, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    Styled, TextAlign, TextRun, Toggled, Window,
};

use super::button::ground;
use super::slide::{paint_slab, slide, Piece};
use super::{flyout, held, Changed, Handler, Held, OpensAt, Pointer, Touch, Typed, Warm};
use crate::material::{focus_ring, Edge, Lit};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, opacity, radius, size, space, text, ActiveLook, Depth, Near};

/// One of a few options.
#[derive(Clone)]
pub struct Segment {
    name: SharedString,
    icon_only: bool,
    sign: Option<Sign>,
}

impl Segment {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: super::one_line(name),
            icon_only: false,
            sign: None,
        }
    }
    pub fn icon(name: impl Into<SharedString>, sign: Sign) -> Self {
        Self {
            name: super::one_line(name),
            icon_only: true,
            sign: Some(sign),
        }
    }
    pub fn sign(mut self, sign: Sign) -> Self {
        self.sign = Some(sign);
        self
    }
}

impl Segment {
    /// The room before the sign, or before words that stand alone.
    fn pad(&self) -> Pixels {
        if self.sign.is_some() {
            size::segment_pad().0
        } else {
            size::segment_pad().1
        }
    }

    /// Paints what shows of it inside `clip`.
    fn paint(
        &self,
        place: Bounds<Pixels>,
        clip: Bounds<Pixels>,
        ink: Hsla,
        window: &mut Window,
        cx: &mut App,
    ) {
        if clip.intersect(&place).is_empty() {
            return;
        }
        if self.icon_only
            && let Some(sign) = self.sign
        {
            window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                sign.paint(
                    place.center().x - size::icon_m() / 2.,
                    place.center().y,
                    size::icon_m(),
                    ink,
                    window,
                    cx,
                );
            });
            return;
        }
        let step = text::label();
        let run = TextRun {
            len: self.name.len(),
            font: step.font(),
            color: ink,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let words = window
            .text_system()
            .shape_line(self.name.clone(), step.size, &[run], None);
        let mut x = place.left() + self.pad();
        let middle = place.center().y;
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            if let Some(sign) = self.sign {
                sign.paint(x, middle, size::icon_m(), ink, window, cx);
                x += size::icon_m() + space::s6();
            }
            // Words that can't be shaped are left out; the name is still read
            // aloud.
            let _ = words.paint(
                gpui::point(x, middle - step.line / 2.),
                step.line,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        });
    }
}

/// A choice between a few options. The chosen one lies under a lit piece that
/// slides along a quiet track and stands in from it by the same gap all
/// round, so both ends share their centres.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    name: SharedString,
    segments: Vec<Segment>,
    chosen: usize,
    /// The option the gallery draws the pointer on.
    over: Option<usize>,
    /// It lies on a piece that holds nothing else like it, so it needs no
    /// track.
    bare: bool,
    /// How far it has come to stand for a choice. Before that both only offer
    /// themselves.
    stands: f32,
    held: Held,
    change: Option<Changed<usize>>,
}

held!(Segmented);

impl Segmented {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        segments: Vec<Segment>,
        chosen: usize,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            segments,
            chosen,
            over: None,
            bare: false,
            stands: 1.,
            held: Held::default(),
            change: None,
        }
    }
    pub fn over(mut self, option: usize) -> Self {
        self.over = Some(option);
        self
    }
    /// Without the track.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }
    pub fn stands(mut self, part: f32) -> Self {
        self.stands = part;
        self
    }
    pub fn on_change(mut self, change: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(Rc::new(change));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let slab = window.use_keyed_state((self.id.clone(), "slab"), cx, |_, _| None);
        let whole = Touch::new(&self.id, self.held, window, cx);
        let places: Rc<Vec<Cell<Bounds<Pixels>>>> =
            Rc::new(self.segments.iter().map(|_| Cell::default()).collect());
        let chosen = self.chosen;
        let corner = size::control_m() / 2.;
        let inset = size::track_inset();
        let seen = places.clone();
        let count = self.segments.len();
        let held_pointer = self.held.pointer;
        let disabled = self.held.disabled;
        let (bare, stands) = (self.bare, self.stands);
        // Words not chosen, in the ink the pointer leaves them in.
        let inks: Rc<Vec<Cell<Hsla>>> = Rc::new(
            self.segments
                .iter()
                .map(|_| Cell::new(look.ink.secondary))
                .collect(),
        );
        let (shown, names) = (inks.clone(), self.segments.clone());
        // How warm the chosen one is under the pointer.
        let heat = Rc::new(Cell::new(0_f32));
        let near = heat.clone();
        let groove = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                if !bare {
                    window.paint_quad(fill(bounds, look.fill.quiet).corner_radii(corner));
                }
                let Some(place) = seen.get(chosen).map(Cell::get) else {
                    return;
                };
                let left = place.left() - bounds.left();
                let at = slide(&slab, left, place.size.width, window, cx);
                let piece = Bounds::new(
                    bounds.origin + gpui::point(at.left(), inset),
                    gpui::size(at.width(), bounds.size.height - inset * 2.),
                );
                let tones = if bare {
                    [look.fill.slab_bare, look.fill.slab_bare_hover]
                } else {
                    [look.fill.slab, look.fill.slab_hover]
                };
                paint_slab(
                    &Piece {
                        shade: if disabled || tones[0].a < 1. {
                            // It would show through the piece.
                            Bounds::default()
                        } else {
                            bounds
                        },
                        bounds: piece,
                        corner: corner - inset,
                        warm: held_pointer.map_or(
                            Warm {
                                down: false,
                                heat: near.get(),
                            },
                            Warm::from,
                        ),
                        tones,
                        lean: at.lean(),
                        part: stands,
                    },
                    &look,
                    window,
                );
                // The slab lights the words it lies under, and only them.
                let part = |from: Pixels, to: Pixels| {
                    Bounds::from_corners(
                        gpui::point(from, bounds.top()),
                        gpui::point(to.max(from), bounds.bottom()),
                    )
                };
                for ((segment, place), ink) in names.iter().zip(seen.iter()).zip(shown.iter()) {
                    let (own, full) = (ink.get(), look.ink.primary);
                    let lit = Hsla {
                        a: own.a + (full.a - own.a) * stands,
                        ..full
                    };
                    for (clip, ink) in [
                        (part(bounds.left(), piece.left()), ink.get()),
                        (part(piece.left(), piece.right()), lit),
                        (part(piece.right(), bounds.right()), ink.get()),
                    ] {
                        segment.paint(place.get(), clip, ink, window, cx);
                    }
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let change = self.change.clone().filter(|_| !self.held.disabled);
        let id = self.id.clone();
        let parts = self.segments.into_iter().enumerate().map(|(i, segment)| {
            let touch = Touch::new(
                &(id.clone(), SharedString::from(i.to_string())).into(),
                Held {
                    pointer: self.over.map(|over| {
                        if over == i {
                            Pointer::Over
                        } else {
                            Pointer::Away
                        }
                    }),
                    ..Held::default()
                },
                window,
                cx,
            )
            .part();
            let here = i == chosen;
            let warm = touch.warm(window, cx);
            let ink = look.ink.primary;
            inks[i].set(warm.tone(look.ink.secondary, ink, ink));
            if here {
                heat.set(warm.heat);
            }
            let press = change
                .clone()
                .map(|change| -> Handler { Rc::new(move |window, cx| change(i, window, cx)) });
            let places = places.clone();
            let el = div()
                .id(("segment", i))
                .role(Role::Tab)
                .aria_label(segment.name.clone())
                .aria_selected(here)
                .when(segment.icon_only, |el| {
                    let tip = super::menu::Tooltip::new(segment.name.clone());
                    el.tooltip(move |_, cx| tip.clone().view(cx))
                })
                .relative()
                .flex()
                .items_center()
                .gap(space::s6())
                .h(size::control_m())
                .pl(segment.pad())
                .pr(if segment.icon_only {
                    segment.pad()
                } else {
                    size::segment_pad().1
                })
                .step(text::label())
                .whitespace_nowrap()
                .child(
                    canvas(move |bounds, _, _| places[i].set(bounds), |_, _, _, _| ())
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                )
                // Only takes the room: the groove paints the words.
                .when(segment.sign.is_some(), |el| {
                    el.child(div().flex_none().size(size::icon_m()))
                })
                .when(!segment.icon_only, |el| {
                    el.child(div().invisible().child(segment.name))
                });
            touch.wire(el, press)
        });
        let parts: Vec<_> = parts.collect();
        let focus = whole.shows_focus(window);
        let keys = self.change;
        let el = div()
            .id(id)
            .role(Role::TabList)
            .aria_label(self.name)
            .relative()
            .flex()
            .flex_none()
            .h(size::control_m())
            .px(inset)
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .child(groove)
            .children(parts)
            .when(focus, |el| el.child(focus_ring(corner, &look)));
        let el = whole.wire(el, None);
        el.on_key_down(move |e, window, cx| {
            let next = match e.keystroke.key.as_str() {
                "left" => chosen.checked_sub(1),
                "right" => Some(chosen + 1).filter(|n| *n < count),
                _ => return,
            };
            cx.stop_propagation();
            if let (Some(next), Some(change)) = (next, keys.as_ref()) {
                change(next, window, cx);
            }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    No,
    Yes,
    /// Some of what it stands for.
    Partly,
}

/// A box to tick.
#[derive(IntoElement)]
pub struct Check {
    id: ElementId,
    name: SharedString,
    checked: Checked,
    words: bool,
    in_list: bool,
    near: Near,
    held: Held,
    change: Option<Changed<bool>>,
}

held!(Check);

impl Check {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, checked: Checked) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            checked,
            words: true,
            in_list: false,
            near: Near::HERE,
            held: Held::default(),
            change: None,
        }
    }
    /// Only the box, where the words stand elsewhere in its row.
    pub fn bare(mut self) -> Self {
        self.words = false;
        self
    }
    /// The list it is in has the keyboard for all its rows.
    pub fn in_list(mut self) -> Self {
        self.in_list = true;
        self
    }
    /// As near as the canvas it lies on.
    pub fn near(mut self, near: Near) -> Self {
        self.near = near;
        self
    }
    pub fn on_change(mut self, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(Rc::new(change));
        self
    }
}

impl RenderOnce for Check {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let mut touch = Touch::new(&self.id, self.held, window, cx);
        if self.in_list {
            touch = touch.part();
        }
        let warm = touch.warm(window, cx);
        let on = self.checked != Checked::No;
        let next = self.checked != Checked::Yes;
        let press = self
            .change
            .map(|change| -> Handler { Rc::new(move |window, cx| change(next, window, cx)) });
        let line = Edge::closed(look.check_line(), line::edge());
        let lit = line.gain(look.edge.hover_gain);
        let near = self.near;
        let side = near.of(size::control_s() - space::s8());
        let corner = near.of(radius::mark());
        let el = div()
            .id(self.id)
            .role(Role::CheckBox)
            .aria_label(self.name.clone())
            .aria_toggled(match self.checked {
                Checked::No => Toggled::False,
                Checked::Yes => Toggled::True,
                Checked::Partly => Toggled::Mixed,
            })
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(side)
                    .bg(if on {
                        warm.tone(look.ink.primary, look.ink.primary, look.main.pressed)
                    } else {
                        look.fill.paper
                    })
                    .lit(
                        corner,
                        if on {
                            look.main_edge()
                        } else {
                            warm.edge(line, lit, lit)
                        },
                    )
                    .when(on, |el| {
                        el.child(
                            Glyph::new(if self.checked == Checked::Partly {
                                Sign::Minus
                            } else {
                                Sign::Tick
                            })
                            .size(near.of(size::mark()))
                            .color(look.ink.on_ink),
                        )
                    })
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(corner, &look))
                    }),
            )
            .when(self.words, |el| {
                el.child(
                    div()
                        .step(text::body())
                        .text_color(look.ink.primary)
                        .child(self.name),
                )
            });
        touch.wire(el, press)
    }
}

/// A small thing that stands for something: a filter, a source, what was
/// added to a question.
#[derive(IntoElement)]
pub struct Chip {
    id: ElementId,
    name: SharedString,
    sign: Option<Sign>,
    picture: Option<gpui::AnyElement>,
    count: Option<SharedString>,
    on: bool,
    flat: bool,
    removable: bool,
    held: Held,
    press: Option<Handler>,
    open: Option<OpensAt>,
}

held!(Chip);

impl Chip {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            sign: None,
            picture: None,
            count: None,
            on: false,
            flat: false,
            removable: false,
            held: Held::default(),
            press: None,
            open: None,
        }
    }
    /// What it opens at a point, on the way down, in place of a press.
    pub fn on_open(
        mut self,
        open: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.open = Some(Rc::new(open));
        self
    }
    pub fn sign(mut self, sign: Sign) -> Self {
        self.sign = Some(sign);
        self
    }
    /// A site's own icon in place of ours.
    pub fn picture(mut self, picture: impl IntoElement) -> Self {
        self.picture = Some(picture.into_any_element());
        self
    }
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    /// One of several in a row, which lies in the surface.
    pub fn flat(mut self) -> Self {
        self.flat = true;
        self
    }
    pub fn removable(mut self) -> Self {
        self.removable = true;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Chip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let warm = touch.warm(window, cx);
        let mut ground = ground(warm, self.on, &look);
        if self.flat {
            let fill = &look.fill;
            ground.tone = warm.tone(fill.quiet, fill.quiet_hover, fill.quiet_pressed);
            ground.edge = None;
            ground.depth = Depth::Level;
        }
        let ink = &look.ink;
        let words = if self.on { ink.primary } else { ink.secondary };
        let words = warm.tone(words, ink.primary, ink.primary);
        let round = size::control_s() / 2.;
        let from = self
            .open
            .as_ref()
            .map(|_| flyout::opener(&self.id, window, cx));
        let lead = self.sign.is_some() || self.picture.is_some();
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.name.clone())
            .aria_selected(self.on)
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s6())
            .h(size::control_s())
            .pl(if lead { space::s6() } else { px_pad() })
            .pr(if self.removable {
                space::s6()
            } else {
                px_pad()
            })
            .bg(ground.tone)
            .shadow(look.shadow(ground.depth))
            .step(text::small())
            .text_color(words)
            .whitespace_nowrap()
            .relative()
            .rounded(round)
            .when_some(ground.edge, |el, edge| el.lit(round, edge))
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .when_some(self.sign, |el, sign| {
                el.child(Glyph::new(sign).size(size::icon_s()).color(words))
            })
            .children(self.picture)
            .child(self.name)
            .when_some(self.count, |el, count| {
                el.child(div().text_color(look.ink.tertiary).child(count))
            })
            .when(self.removable, |el| {
                el.child(
                    Glyph::new(Sign::Close)
                        .size(size::dot() * 2.)
                        .color(look.ink.tertiary),
                )
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(round, &look))
            });
        match (self.open, from) {
            (Some(open), Some((spot, records))) => touch.opens(el.child(records), spot, open),
            _ => touch.wire(el, self.press),
        }
    }
}

fn px_pad() -> Pixels {
    space::s8() + space::s2()
}
