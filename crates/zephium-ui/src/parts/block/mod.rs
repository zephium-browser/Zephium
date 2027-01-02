//! The pieces a finding is made of, wherever it stands: in a search, in what
//! an agent makes, in a talk. Each draws itself in every state it can be in,
//! says how high it is, and has no box around it: what can be taken in the
//! hand is a tile, all else stands on the ground itself.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, ElementId, Hsla, InteractiveElement as _, ParentElement, RenderImage, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::answer::ringed;
use super::found::{even, fit, fit_told, high, lines, say, site_mark, Scale, Still, Whose};
use super::Typed as _;
use crate::tokens::{radius, text, ActiveLook as _, Look, Step};

mod bars;
mod choice;
mod compare;
mod crown;
mod curve;
mod days;
mod due;
mod duel;
mod films;
mod fork;
mod kit;
mod letter;
mod one;
mod pictures;
mod piece;
mod places;
mod sky;
mod steps;
mod table;
mod ticket;
mod to_come;
mod works;

pub use bars::{Amount, Amounts};
pub use choice::{Choice, Pick};
pub use compare::{Compare, Each, Held, Measure, Measured};
pub use crown::Crown;
pub use curve::{Course, Curve};
pub use days::{Day, Days, Stop};
pub use due::{Due, DueDay};
pub use duel::Duel;
pub use films::{Film, Films};
pub use fork::{Fork, ForkEnd};
pub use kit::{Check, Kit, Sum};
pub use letter::Letter;
pub use one::One;
pub use pictures::{Pictures, Shot};
pub use piece::Piece;
pub use places::{Pin, Places, Written};
pub use sky::{Sky, SkyDay};
pub use steps::{StepOf, Steps};
pub use table::{Entry, Table};
pub use ticket::{Leg, Ticket, Tickets};
pub use to_come::{Form, ToCome};
pub use works::{Case, Node, Spot, Works, WorksWay};

/// What a person does to a block.
#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    /// Goes to what a thing or a value is from.
    Open(usize),
    /// Has another of its kind in the place of this one.
    Swap { part: usize, by: isize },
    /// Settles on one of several.
    Take(usize),
    /// Goes to a step of something that runs.
    Step(usize),
    /// Opens a part to see what is in it, or closes it.
    Look(usize),
    /// Gives an answer.
    Say(usize),
    /// Back to where one was before.
    Back,
}

pub type Does = Rc<dyn Fn(Deed, &mut Window, &mut App)>;

/// Something that is known, is on its way, or that nobody tells.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Val {
    #[default]
    None,
    Coming,
    Is(SharedString),
}

impl Val {
    pub fn known(&self) -> Option<&SharedString> {
        match self {
            Self::Is(words) => Some(words),
            _ => None,
        }
    }

    /// The same read aloud.
    fn said(&self) -> SharedString {
        self.known().cloned().unwrap_or_default()
    }
}

impl<T: Into<SharedString>> From<T> for Val {
    fn from(words: T) -> Self {
        Self::Is(words.into())
    }
}

/// From the name of a block to what is in it.
const UNDER_NAME: f32 = 14.;

/// What a block is called: quiet, for what is in it is what one looks at.
fn name_of(name: &SharedString, look: &Look, s: Scale) -> Option<Div> {
    (!name.is_empty())
        .then(|| say(name.clone(), text::label(), 1, look.ink.tertiary, s).mb(s.at(UNDER_NAME)))
}

/// The number of a model, small below what the thing is called.
fn code(words: &SharedString, look: &Look, s: Scale) -> Option<Div> {
    let said = || say(words.clone(), text::small(), 1, look.ink.tertiary, s);
    (!words.is_empty()).then(|| said().mt(s.at(CODE)))
}

fn code_high(words: &SharedString) -> f32 {
    match words.is_empty() {
        true => 0.,
        false => high(text::small(), 1) + CODE,
    }
}

const CODE: f32 = 2.;

fn name_high(name: &SharedString) -> f32 {
    match name.is_empty() {
        true => 0.,
        false => f32::from(text::label().line) + UNDER_NAME,
    }
}

/// A place whose words are not there yet, as wide as they will about be.
fn waits(step: Step, wide: f32, look: &Look, s: Scale) -> Div {
    let line = s.of(step.line);
    div().h(line).flex().items_center().child(
        div()
            .w(s.at(wide))
            .max_w_full()
            .h(s.of(step.size) * 0.62)
            .rounded_full()
            .bg(look.ink.primary.opacity(0.06)),
    )
}

/// A value in its place, also while it comes.
fn val(value: &Val, step: Step, ink: Hsla, wide: f32, look: &Look, s: Scale) -> Option<Div> {
    match value {
        Val::None => None,
        Val::Coming => Some(waits(step, wide, look, s)),
        Val::Is(words) => Some(say(words.clone(), step, 1, ink, s).figures()),
    }
}

/// Whose it is: a small mark, and the name where there is room.
fn whose(of: &Whose, wide: f32, look: &Look, s: Scale, cx: &App) -> Div {
    const SIDE: f32 = 14.;
    let room = wide - if of.icon.is_some() { SIDE + 6. } else { 0. };
    let name = fit(&of.name, text::small(), room, 1, cx);
    div()
        .flex()
        .items_center()
        .gap(s.at(6.))
        .min_w_0()
        .when_some(of.icon.clone(), |el, icon| {
            el.child(site_mark(Some(icon), SIDE, look, s))
        })
        .child(say(name, text::small(), 1, look.ink.tertiary, s))
}

/// As wide as some words need it to stand on one line, from far as well.
fn room_for(words: &str, step: Step, cx: &App) -> f32 {
    (super::found::width(words, step, cx) * 1.03).ceil() + 1.
}

/// `el` that does something when it is pressed, or reached with the keys. It is
/// called `name` where it is read aloud.
fn pressed(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    el: Div,
    deed: Deed,
    does: &Option<Does>,
    look: &Look,
) -> gpui::AnyElement {
    use gpui::IntoElement as _;
    let el = el.id(id);
    let Some(does) = does.clone() else {
        return el.into_any_element();
    };
    let (ring, key, again) = (look.focus, does.clone(), deed.clone());
    el.role(Role::Button)
        .aria_label(name.into())
        .tab_index(0)
        .cursor_pointer()
        .focus_visible(move |el| ringed(el, ring))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            does(deed.clone(), window, cx);
        })
        .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
            if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                cx.stop_propagation();
                key(again.clone(), window, cx);
            }
        })
        .into_any_element()
}

/// What stands where a picture would, when there is none: the thing by its
/// name, large, with the mark of whoever makes or sells it.
fn named(name: &SharedString, of: &Whose, wide: f32, look: &Look, s: Scale, cx: &App) -> Div {
    const IN: f32 = 12.;
    const MARK: f32 = 24.;
    let (step, room) = (text::heading(), wide - 2. * IN);
    let most = lines(name, step, room, 3, cx).max(1);
    let mark = of.icon.clone();
    div()
        .size_full()
        .p(s.at(IN))
        .flex()
        .flex_col()
        .justify_between()
        .rounded(s.of(radius::groove()))
        .bg(look.fill.quiet)
        .child(div().h(s.at(MARK)).when_some(mark, |el, icon| {
            el.child(site_mark(Some(icon), MARK, look, s))
        }))
        .child(say(
            fit(name, step, room, 3, cx),
            step,
            most,
            look.ink.primary,
            s,
        ))
}

type Icon = Option<Arc<RenderImage>>;
