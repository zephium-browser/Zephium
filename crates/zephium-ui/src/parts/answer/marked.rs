//! Words one marks with the pointer, to take them along. A press and a drag
//! mark from anywhere in an answer to anywhere else in it, as on a page.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    canvas, point, App, Bounds, CursorStyle, DispatchPhase, HitboxBehavior, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Styled, TextLayout,
};

use super::prose::ROOM;
use crate::tokens::ActiveLook;

/// What everything that is read in one answer or one conversation shares.
#[derive(Clone, Default)]
pub struct Marks {
    state: Rc<State>,
    /// On something that is pressed as a whole.
    pressed: bool,
    /// The row these words stand in, and how many texts of it were drawn.
    row: u32,
    drawn: Rc<Cell<u32>>,
}

#[derive(Default)]
struct State {
    /// The words as they were drawn last, in their order, and when.
    texts: RefCell<BTreeMap<u64, (TextLayout, u64)>>,
    time: Cell<u64>,
    /// The first text of this time. It hears a press for all of them.
    first: Cell<Option<u64>>,
    from: Cell<Option<Spot>>,
    to: Cell<Option<Spot>>,
    /// The button is down since a press in this text, and has moved.
    held: Cell<Option<u64>>,
    moved: Cell<bool>,
    /// A drag here moves the view.
    off: Cell<bool>,
}

/// A place in the words: which text, and how far into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Spot(u64, usize);

impl Marks {
    /// The same for words on something that is pressed as a whole, where the
    /// pointer says so.
    pub fn pressed(&self) -> Self {
        Self {
            pressed: true,
            ..self.clone()
        }
    }

    /// The same for the `row`th of many rows, of which only some are drawn.
    /// What is marked reaches over the ones between.
    pub fn row(&self, row: usize) -> Self {
        Self {
            row: row as u32,
            drawn: Rc::default(),
            ..self.clone()
        }
    }

    /// Everything is about to be drawn again.
    pub fn anew(&self, off: bool) {
        let state = &self.state;
        // Words that are marked are kept while they are out of sight.
        if state.from.get().is_none() {
            state.texts.borrow_mut().clear();
        }
        state.time.set(state.time.get() + 1);
        state.first.set(None);
        state.off.set(off);
        self.drawn.set(0);
    }

    /// Whether there was something to let go of.
    pub fn clear(&self) -> bool {
        self.state.held.set(None);
        self.state.moved.set(false);
        self.state.to.set(None);
        self.state.from.take().is_some()
    }

    /// What is marked, as it would be written down.
    pub fn words(&self) -> Option<String> {
        let (from, to) = self.ends()?;
        let texts = self.state.texts.borrow();
        let mut out = String::new();
        let mut before: Option<(u64, Bounds<Pixels>)> = None;
        for (&i, (text, _)) in texts.range(from.0..=to.0) {
            let words = text.text();
            let end = if i == to.0 { to.1 } else { words.len() };
            let start = if i == from.0 { from.1 } else { 0 };
            let part = plain(words.get(start.min(end)..end.min(words.len()))?);
            let now = text.bounds();
            if let Some((row, before)) = before {
                let line = text.line_height();
                // Rows may have moved since the other one was drawn.
                out.push_str(if row != i >> 16 {
                    "\n\n"
                } else if (now.top() - before.top()).abs() < line / 2. {
                    "\t"
                } else if now.top() - before.bottom() > line / 2. {
                    "\n\n"
                } else {
                    "\n"
                });
            }
            before = Some((i >> 16, now));
            out.push_str(&part);
        }
        (!out.trim().is_empty()).then(|| out.trim().to_owned())
    }

    /// Whether this text follows the pointer: the one the press was in, or
    /// the first in sight once that one is out of it.
    fn holds(&self, mine: u64) -> bool {
        let state = &self.state;
        let Some(held) = state.held.get() else {
            return false;
        };
        let time = state.time.get();
        let seen = |text| {
            let texts = state.texts.borrow();
            texts.get(&text).is_some_and(|(_, at)| *at == time)
        };
        held == mine || state.first.get() == Some(mine) && !seen(held)
    }

    fn ends(&self) -> Option<(Spot, Spot)> {
        let (from, to) = (self.state.from.get()?, self.state.to.get()?);
        (from != to).then(|| (from.min(to), from.max(to)))
    }

    /// What is marked of this text.
    fn of(&self, text: u64, long: usize) -> Option<Range<usize>> {
        let (from, to) = self.ends()?;
        if text < from.0 || text > to.0 {
            return None;
        }
        let start = if text == from.0 { from.1 } else { 0 };
        let end = if text == to.0 { to.1 } else { long };
        (start < end).then_some(start..end)
    }

    /// The place in the words nearest to the pointer.
    fn near(&self, at: gpui::Point<Pixels>) -> Option<Spot> {
        let texts = self.state.texts.borrow();
        let time = self.state.time.get();
        let here = texts.iter().filter(|(_, (_, at))| *at == time);
        let away =
            |from: Pixels, to: Pixels, at: Pixels| f32::from((from - at).max(at - to)).max(0.);
        let (&i, (text, _)) = here.min_by(|(_, (a, _)), (_, (b, _))| {
            let far = |text: &TextLayout| {
                let b = text.bounds();
                // A line beside the pointer is nearer than one above it.
                away(b.left(), b.right(), at.x) + away(b.top(), b.bottom(), at.y) * 4.
            };
            far(a).total_cmp(&far(b))
        })?;
        let into = text.index_for_position(at);
        Some(Spot(i, into.unwrap_or_else(|end| end)))
    }

    /// The ground of what is marked, to be drawn before the words.
    pub(crate) fn under(&self, text: TextLayout) -> (impl IntoElement, Rc<Cell<u64>>) {
        let (marks, mine) = (self.clone(), Rc::new(Cell::new(0)));
        let place = mine.clone();
        let ground = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, cx| {
                if !marks.pressed {
                    window.set_cursor_style(CursorStyle::IBeam, &hitbox);
                }
                let n = marks.drawn.replace(marks.drawn.get() + 1);
                let (state, spot) = (&marks.state, u64::from(marks.row) << 16 | u64::from(n));
                place.set(spot);
                if state.first.get().is_none() {
                    state.first.set(Some(spot));
                }
                let drawn = (text.clone(), state.time.get());
                state.texts.borrow_mut().insert(spot, drawn);
                let Some(marked) = marks.of(place.get(), text.len()) else {
                    return;
                };
                let ink = cx.look().marked;
                for part in lines(&text, marked) {
                    window.paint_quad(gpui::fill(part, ink));
                }
            },
        )
        .absolute()
        .inset_0();
        (ground, mine)
    }

    /// What follows the pointer, to be drawn after the words.
    pub(crate) fn over(
        &self,
        text: TextLayout,
        mine: Rc<Cell<u64>>,
        change: Rc<dyn Fn(&mut App)>,
    ) -> impl IntoElement {
        let marks = self.clone();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                if marks.state.off.get() {
                    return;
                }
                let (mine, state) = (mine.get(), marks.clone());
                let changed = change.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if e.button != MouseButton::Left {
                        return;
                    }
                    // A press anywhere lets go of what was marked.
                    if phase == DispatchPhase::Capture {
                        if state.state.first.get() == Some(mine)
                            && !e.modifiers.shift
                            && state.clear()
                        {
                            changed(cx);
                        }
                        return;
                    }
                    if !hitbox.is_hovered(window) {
                        return;
                    }
                    let at = text.index_for_position(e.position);
                    let at = at.unwrap_or_else(|end| end);
                    let whole = || text.text();
                    let (from, to) = match e.click_count {
                        0 | 1 => (at, at),
                        2 => word(&whole(), at),
                        _ => (0, whole().len()),
                    };
                    if !(e.modifiers.shift && state.state.from.get().is_some()) {
                        state.state.from.set(Some(Spot(mine, from)));
                    }
                    state.state.to.set(Some(Spot(mine, to)));
                    state.state.held.set(Some(mine));
                    state.state.moved.set(from != to);
                    changed(cx);
                });
                let (state, changed) = (marks.clone(), change.clone());
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble || !state.holds(mine) {
                        return;
                    }
                    if e.pressed_button != Some(MouseButton::Left) {
                        state.state.held.set(None);
                        return;
                    }
                    let to = state.near(e.position);
                    if to != state.state.to.get() {
                        state.state.to.set(to);
                        state.state.moved.set(true);
                        changed(cx);
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if e.button != MouseButton::Left
                        || phase != DispatchPhase::Bubble
                        || !marks.holds(mine)
                    {
                        return;
                    }
                    marks.state.held.set(None);
                    // Who marked something pressed nothing.
                    if marks.state.moved.get() {
                        cx.stop_propagation();
                        window.refresh();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

/// The lines a part of these words stands on.
fn lines(text: &TextLayout, part: Range<usize>) -> Vec<Bounds<Pixels>> {
    let (Some(from), Some(to)) = (
        text.position_for_index(part.start),
        text.position_for_index(part.end),
    ) else {
        return vec![];
    };
    let (all, high) = (text.bounds(), text.line_height());
    let mut out = vec![];
    let mut top = from.y;
    while top <= to.y + high / 2. {
        let first = (top - from.y).abs() < high / 2.;
        let last = (top - to.y).abs() < high / 2.;
        let left = if first { from.x } else { all.left() };
        let right = if last { to.x } else { all.right() };
        if right > left && top < all.bottom() {
            out.push(Bounds::from_corners(
                point(left, top),
                point(right, top + high),
            ));
        }
        top += high;
    }
    out
}

/// The word around a place in it.
fn word(words: &str, at: usize) -> (usize, usize) {
    let at = (0..=at.min(words.len()))
        .rev()
        .find(|i| words.is_char_boundary(*i))
        .unwrap_or(0);
    let ends = |c: char| !(c.is_alphanumeric() || matches!(c, '\'' | '’' | '-' | '_' | '.' | ','));
    let from = words[..at]
        .char_indices()
        .rev()
        .find(|(_, c)| ends(*c))
        .map_or(0, |(i, c)| i + c.len_utf8());
    let to = words[at..].find(ends).map_or(words.len(), |i| at + i);
    let within = &words[from..to];
    let short = within.trim_end_matches(['.', ',']);
    (from, from + short.len())
}

/// Without the room that is kept for the marks of pages.
fn plain(words: &str) -> String {
    words.replace(ROOM, "").replace('\u{a0}', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_press_marks_the_word_and_not_what_ends_it() {
        let words = "It costs €1,299.50, today.";
        let at = words.find("299").unwrap();
        let (from, to) = word(words, at);
        assert_eq!(&words[from..to], "1,299.50");
        // After the last word it is still that one.
        let (from, to) = word(words, words.len());
        assert_eq!(&words[from..to], "today");
        let at = words.find("today").unwrap() + 2;
        let (from, to) = word(words, at);
        assert_eq!(&words[from..to], "today");
        assert_eq!(
            plain(&format!("folds.{ROOM} It is 10\u{a0}kg")),
            "folds. It is 10 kg"
        );
    }
}
