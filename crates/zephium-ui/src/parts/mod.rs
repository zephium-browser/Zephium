//! Zephium's controls. Values come in and choices go out; nothing here knows
//! the product.

pub mod adding;
mod announce;
pub mod answer;
mod ask;
pub mod beside;
pub mod block;
mod button;
pub mod capsule;
pub mod card;
mod choice;
mod coming;
pub mod companion;
pub mod composer;
pub mod cover;
mod dial;
pub mod dots;
mod drawing;
pub mod field;
mod find;
mod flyout;
pub mod folder;
pub mod found;
pub mod ground;
mod halt;
pub mod inline;
pub mod island;
pub mod launcher;
mod marks;
pub(crate) mod menu;
pub mod minds;
mod month;
mod name;
mod notice;
pub mod offer;
mod person;
pub mod place;
mod release;
mod row;
mod scene;
pub mod session;
mod setting;
pub mod sidebar;
mod slide;
mod slip;
pub mod table;
mod tell;
mod text_field;
pub mod tile;
mod todo;
pub mod tools;
mod tuner;

pub use announce::Announcer;
pub use ask::{Ask, AskFact};
pub use button::{Button, ButtonKind, ButtonSize, MenuButton, SplitButton};
pub use choice::{Check, Checked, Chip, Segment, Segmented};
pub use coming::coming;
pub use dial::{Dial, DialMark, Share};
pub use drawing::Drawing;
pub use find::FindBar;
pub use flyout::{covers, flyouts, menu_at, menus_open, panel_size, Body, Flyout, Opens};
pub use halt::Halt;
pub use marks::{
    seen, site, to_render, AppIcon, AppTile, Badge, Dot, KeyHint, Lead, Private, Progress, RunMark,
    RunState, Tone, Turning,
};
pub use menu::{Menu, MenuItem, Tooltip};
pub use month::{Month, MonthDay};
pub use name::{cut_name, ending_at, file_name, one_line, whole_words, Name};
pub use notice::Notice;
pub use person::{Avatar, Face, FaceChoice};
use release::Release;
pub use row::{Cover, Fold, Indicators, ListRow, TabRow};
pub use scene::{PictureTile, Scene, SceneCard, Swatch, Word};
pub use setting::{KeyPlate, SettingRow};
pub use slide::{Slider, Switch};
pub use slip::{Ground, Place, Slip};
pub use tell::{Reply, TellRow};
pub use text_field::{SearchField, TextBlock, TextField};
pub use todo::{Stand, StandButton, StandMark, Weight};
pub use tuner::{Depth, Tuner};

use std::cell::Cell;
use std::rc::Rc;
use std::sync::LazyLock;

use gpui::{
    point, px, AccessibleAction, App, Bounds, ElementId, Entity, FocusHandle, Font, FontFeatureTag,
    FontFeatures, FontWeight, Hsla, InteractiveElement, KeyDownEvent, MouseButton, Pixels, Point,
    StatefulInteractiveElement, Styled, Window,
};

use crate::material::{mix, Edge};
use crate::movement::Opening;
use crate::tokens::{space, text, ActiveLook as _, Step};

pub type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
pub type Changed<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
/// Opens something at the point it is given: under the pointer, or under the
/// control for the keys.
pub type OpensAt = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

/// Where the pointer is on a control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pointer {
    #[default]
    Away,
    Over,
    Down,
}

/// A control as the pointer leaves it: under the finger, or somewhere between
/// cold and warm.
#[derive(Clone, Copy, Debug, Default)]
pub struct Warm {
    pub down: bool,
    /// From 0, with the pointer away, to 1.
    pub heat: f32,
}

impl From<Pointer> for Warm {
    fn from(pointer: Pointer) -> Self {
        Self {
            down: pointer == Pointer::Down,
            heat: if pointer == Pointer::Away { 0. } else { 1. },
        }
    }
}

impl Warm {
    /// A press answers at once; the rest comes and goes.
    pub fn tone(self, away: Hsla, over: Hsla, down: Hsla) -> Hsla {
        if self.down {
            down
        } else {
            mix(away, over, self.heat)
        }
    }
    pub fn edge(self, away: Edge, over: Edge, down: Edge) -> Edge {
        if self.down {
            down
        } else {
            away.toward(over, self.heat)
        }
    }
}

/// What every control shares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// A pointer state to draw whatever the pointer does, for the gallery.
    pub pointer: Option<Pointer>,
    /// The keyboard is here, for owners that keep focus themselves.
    pub focused: bool,
    pub disabled: bool,
}

/// The shared states as builder calls.
macro_rules! held {
    ($name:ident) => {
        impl $name {
            pub fn held(mut self, held: $crate::parts::Held) -> Self {
                self.held = held;
                self
            }
            pub fn pointer(mut self, pointer: $crate::parts::Pointer) -> Self {
                self.held.pointer = Some(pointer);
                self
            }
            pub fn focused(mut self, focused: bool) -> Self {
                self.held.focused = focused;
                self
            }
            pub fn disabled(mut self, disabled: bool) -> Self {
                self.held.disabled = disabled;
                self
            }
        }
    };
}
pub(crate) use held;

/// One control's pointer and focus, kept across frames.
pub struct Touch {
    pointer: Entity<Pointer>,
    heat: Entity<Opening>,
    focus: FocusHandle,
    held: Held,
}

impl Touch {
    pub fn new(id: &ElementId, held: Held, window: &mut Window, cx: &mut App) -> Self {
        let pointer = window.use_keyed_state((id.clone(), "pointer"), cx, |_, _| Pointer::Away);
        let heat = window.use_keyed_state((id.clone(), "heat"), cx, |_, _| Opening::warmth());
        let focus = window
            .use_keyed_state((id.clone(), "focus"), cx, |_, cx| {
                cx.focus_handle().tab_stop(true)
            })
            .read(cx)
            .clone();
        Self {
            pointer,
            heat,
            focus,
            held,
        }
    }

    /// For a part of a control that takes the keyboard as a whole.
    pub fn part(mut self) -> Self {
        self.focus = self.focus.tab_stop(false);
        self
    }

    pub fn pointer(&self, cx: &App) -> Pointer {
        if self.held.disabled {
            return Pointer::Away;
        }
        self.held.pointer.unwrap_or(*self.pointer.read(cx))
    }

    /// How warm it is now. Asks for frames until it has settled.
    pub fn warm(&self, window: &mut Window, cx: &mut App) -> Warm {
        let pointer = self.pointer(cx);
        if self.held.pointer.is_some() || self.held.disabled {
            return pointer.into();
        }
        let now = cx.background_executor().now();
        let reduce = cx.look().reduce_motion;
        let (heat, moving) = self.heat.update(cx, |heat, _| {
            heat.turn(pointer != Pointer::Away, reduce);
            let moving = heat.step(now);
            (heat.part(), moving)
        });
        if moving {
            window.request_animation_frame();
        }
        Warm {
            down: pointer == Pointer::Down,
            heat,
        }
    }

    /// The control itself has the keyboard, not the list around it.
    pub fn holds(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// The keyboard is here and was used to get here.
    pub fn shows_focus(&self, window: &Window) -> bool {
        !self.held.disabled
            && (self.held.focused
                || self.focus.is_focused(window) && window.last_input_was_keyboard())
    }

    /// Only follows the pointer, for a part that has its own keyboard.
    pub fn near<E: StatefulInteractiveElement>(&self, el: E) -> E {
        let pointer = self.pointer.clone();
        el.on_hover(move |inside, _, cx| {
            let to = if *inside {
                Pointer::Over
            } else {
                Pointer::Away
            };
            pointer.update(cx, |pointer, cx| {
                if *pointer != to {
                    *pointer = to;
                    cx.notify();
                }
            });
        })
    }

    /// Follows the pointer, takes the keyboard and runs `press` for a click,
    /// Return or Space.
    pub fn wire<E>(&self, el: E, press: Option<Handler>) -> E
    where
        E: InteractiveElement + StatefulInteractiveElement + Styled,
    {
        self.follow(el, press, None)
    }

    /// Like [`Self::wire`] for a control that opens something: it opens on the
    /// way down, so the press can be held and taken to what came out. `from`
    /// is where the control stands, so a press there closes it again.
    pub fn opens<E>(&self, el: E, from: Rc<Cell<Bounds<Pixels>>>, open: OpensAt) -> E
    where
        E: InteractiveElement + StatefulInteractiveElement + Styled,
    {
        if self.held.disabled {
            return el.aria_disabled(true);
        }
        let under =
            |from: &Rc<Cell<Bounds<Pixels>>>| from.get().bottom_left() + point(px(0.), space::s4());
        let (spot, keys) = (from.clone(), open.clone());
        let (by_reader, said) = (from.clone(), open.clone());
        let down: OpensAt =
            Rc::new(move |at, window, cx| flyout::opening(&from, false, || open(at, window, cx)));
        self.follow(el, None, Some(down))
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    if !e.is_held {
                        flyout::opening(&spot, true, || keys(under(&spot), window, cx));
                    }
                }
            })
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                flyout::opening(&by_reader, true, || said(under(&by_reader), window, cx))
            })
    }

    fn follow<E>(&self, el: E, press: Option<Handler>, down_opens: Option<OpensAt>) -> E
    where
        E: InteractiveElement + StatefulInteractiveElement + Styled,
    {
        if self.held.disabled {
            return el.aria_disabled(true);
        }
        let set = |pointer: &Entity<Pointer>, to: Pointer| {
            let pointer = pointer.clone();
            move |cx: &mut App| {
                pointer.update(cx, |p, cx| {
                    if *p != to {
                        *p = to;
                        cx.notify();
                    }
                })
            }
        };
        let (over, away) = (
            set(&self.pointer, Pointer::Over),
            set(&self.pointer, Pointer::Away),
        );
        let (down, up) = (
            set(&self.pointer, Pointer::Down),
            set(&self.pointer, Pointer::Over),
        );
        let left = set(&self.pointer, Pointer::Away);
        let el = el
            .track_focus(&self.focus)
            .on_hover(move |inside, _, cx| if *inside { over(cx) } else { away(cx) })
            .on_mouse_down(MouseButton::Left, move |e, window, cx| {
                // A click acts without taking the keyboard from where it was.
                window.prevent_default();
                down(cx);
                if let Some(open) = &down_opens {
                    // Nor is the row it stands in pressed.
                    cx.stop_propagation();
                    open(e.position, window, cx);
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up(cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| left(cx));
        let Some(press) = press else {
            return el;
        };
        let keys = press.clone();
        el.on_click(move |click, window, cx| {
            // A key has acted on its way down; its release is no second press.
            if !click.is_keyboard() {
                press(window, cx)
            }
        })
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                cx.stop_propagation();
                // A key held down presses once.
                if !e.is_held {
                    keys(window, cx);
                }
            }
        })
    }
}

impl Step {
    /// The face at this step's weight, for words painted by hand.
    pub fn font(&self) -> Font {
        Font {
            weight: FontWeight(self.weight),
            ..gpui::font(text::family())
        }
    }
}

/// What makes all figures equally wide.
fn tabular() -> FontFeatures {
    static TABULAR: LazyLock<FontFeatures> =
        LazyLock::new(|| FontFeatures::new(FontFeatureTag::new(*b"tnum").map(|tag| (tag, 1))));
    TABULAR.clone()
}

/// Type steps on any element.
pub trait Typed: Styled + Sized {
    fn step(self, step: Step) -> Self {
        self.font_family(text::family())
            .text_size(step.size)
            .line_height(step.line)
            .font_weight(FontWeight(step.weight))
    }

    /// Figures that are all equally wide, so they stand under each other and
    /// a clock does not wobble.
    fn figures(self) -> Self {
        self.font_features(tabular())
    }

    /// Keep a whole number of lines, with an ellipsis on the last one.
    fn lines(self, count: usize) -> Self {
        if count == 1 {
            self.one_line()
        } else {
            self.line_clamp(count).text_ellipsis()
        }
    }

    /// One line that ends in an ellipsis.
    fn one_line(self) -> Self {
        self.whitespace_nowrap().overflow_hidden().text_ellipsis()
    }
}

impl<T: Styled> Typed for T {}
