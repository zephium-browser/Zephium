use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, App, Bounds, ContentMask, ElementId, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    TextAlign, TextRun, Toggled, Window,
};

use super::slide::{paint_slab, slide, Piece};
use super::{held, Changed, Handler, Held, Pointer, Touch, Typed};
use crate::glyph::{Glyph, Sign};
use crate::material::{focus_ring, Edge, Lit};
use crate::tokens::{line, opacity, radius, size, space, text, ActiveLook};

/// One of a few options.
#[derive(Clone)]
pub struct Segment {
    name: SharedString,
    sign: Option<Sign>,
}

impl Segment {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            sign: None,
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
            size::pad_m().0
        } else {
            size::pad_m().1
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

/// A choice between a few options: one long quiet button, and the chosen
/// option is a lit button that slides along it.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    name: SharedString,
    segments: Vec<Segment>,
    chosen: usize,
    /// The option the gallery draws the pointer on.
    over: Option<usize>,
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
            held: Held::default(),
            change: None,
        }
    }
    pub fn over(mut self, option: usize) -> Self {
        self.over = Some(option);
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
        let seen = places.clone();
        let count = self.segments.len();
        let held_pointer = self.held.pointer;
        let disabled = self.held.disabled;
        // Words not chosen, in the ink the pointer leaves them in.
        let inks: Rc<Vec<Cell<Hsla>>> = Rc::new(
            self.segments
                .iter()
                .map(|_| Cell::new(look.ink.secondary))
                .collect(),
        );
        let (shown, names) = (inks.clone(), self.segments.clone());
        // The pointer is on the chosen one.
        let over = Rc::new(Cell::new(false));
        let near = over.clone();
        let groove = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                window.paint_quad(fill(bounds, look.fill.quiet).corner_radii(corner));
                let Some(place) = seen.get(chosen).map(Cell::get) else {
                    return;
                };
                let left = place.left() - bounds.left();
                let at = slide(&slab, left, place.size.width, window, cx);
                // As high as its track: a button lying on a longer one.
                let piece = Bounds::new(
                    bounds.origin + gpui::point(at.left(), Pixels::ZERO),
                    gpui::size(at.width(), bounds.size.height),
                );
                let lit = near.get() || held_pointer.is_some_and(|p| p != Pointer::Away);
                // At the track's round ends a shadow would fall beside it.
                let straight = Bounds::from_corners(
                    gpui::point(bounds.left() + corner, bounds.top()),
                    gpui::point(bounds.right() - corner, bounds.bottom()),
                );
                paint_slab(
                    &Piece {
                        shade: if disabled {
                            // It would show through the faded piece.
                            Bounds::default()
                        } else {
                            straight
                        },
                        bounds: piece,
                        corner,
                        pointer: if lit { Pointer::Over } else { Pointer::Away },
                        lean: at.lean(),
                        index: None,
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
                    for (clip, ink) in [
                        (part(bounds.left(), piece.left()), ink.get()),
                        (part(piece.left(), piece.right()), look.ink.primary),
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
            if touch.pointer(cx) != Pointer::Away {
                inks[i].set(look.ink.primary);
                over.set(over.get() || here);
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
                .relative()
                .flex()
                .items_center()
                .gap(space::s6())
                .h(size::control_m())
                .pl(segment.pad())
                .pr(size::pad_m().1)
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
                .child(div().invisible().child(segment.name));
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
            held: Held::default(),
            change: None,
        }
    }
    /// Only the box, where the words stand elsewhere in its row.
    pub fn bare(mut self) -> Self {
        self.words = false;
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
        let touch = Touch::new(&self.id, self.held, window, cx);
        let pointer = touch.pointer(cx);
        let on = self.checked != Checked::No;
        let next = self.checked != Checked::Yes;
        let press = self
            .change
            .map(|change| -> Handler { Rc::new(move |window, cx| change(next, window, cx)) });
        let gain = if pointer == Pointer::Away {
            1.
        } else {
            look.edge.hover_gain
        };
        let side = size::control_s() - space::s8();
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
                    .bg(match (on, pointer) {
                        (true, Pointer::Down) => look.main.pressed,
                        (true, _) => look.ink.primary,
                        (false, _) => look.fill.paper,
                    })
                    .lit(
                        radius::mark(),
                        if on {
                            look.main_edge()
                        } else {
                            Edge::closed(look.check_line(), line::edge()).gain(gain)
                        },
                    )
                    .when(on, |el| {
                        el.child(
                            Glyph::new(if self.checked == Checked::Partly {
                                Sign::Minus
                            } else {
                                Sign::Tick
                            })
                            .size(size::mark())
                            .color(look.ink.on_ink),
                        )
                    })
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(radius::mark(), &look))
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
    removable: bool,
    held: Held,
    press: Option<Handler>,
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
            removable: false,
            held: Held::default(),
            press: None,
        }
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
        let pointer = touch.pointer(cx);
        let tone = match pointer {
            Pointer::Away if self.on => look.fill.quiet_on,
            Pointer::Away => look.fill.quiet,
            Pointer::Over => look.fill.quiet_hover,
            Pointer::Down => look.fill.quiet_pressed,
        };
        let words = if self.on || pointer != Pointer::Away {
            look.ink.primary
        } else {
            look.ink.secondary
        };
        let round = size::control_s() / 2.;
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
            .bg(tone)
            .step(text::small())
            .text_color(words)
            .whitespace_nowrap()
            .relative()
            .rounded(round)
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
        touch.wire(el, self.press)
    }
}

fn px_pad() -> Pixels {
    space::s8() + space::s2()
}
