//! Words one marks with the pointer, to take them along. A press and a drag
//! mark from anywhere in an answer to anywhere else in it, as on a page.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    canvas, point, App, Bounds, CursorStyle, DispatchPhase, HitboxBehavior, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Styled, TextLayout,
};

use super::prose::ROOM;
use crate::tokens::ActiveLook;

/// What everything that is read in one answer shares.
#[derive(Clone, Default)]
pub struct Marks(Rc<State>, bool);

#[derive(Default)]
struct State {
    /// The words as they are drawn now, in their order.
    texts: RefCell<Vec<TextLayout>>,
    from: Cell<Option<Spot>>,
    to: Cell<Option<Spot>>,
    /// The button is down since a press in this text, and has moved.
    held: Cell<Option<usize>>,
    moved: Cell<bool>,
    /// A drag here moves the view.
    off: Cell<bool>,
}

/// A place in the words: which text, and how far into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Spot(usize, usize);

impl Marks {
    /// The same for words on something that is pressed as a whole, where the
    /// pointer says so.
    pub fn pressed(&self) -> Self {
        Self(self.0.clone(), true)
    }

    /// Everything is about to be drawn again.
    pub fn anew(&self, off: bool) {
        self.0.texts.borrow_mut().clear();
        self.0.off.set(off);
    }

    /// Where the first mark of a page stands in the words as they are drawn.
    #[cfg(feature = "check-app")]
    pub fn first_page(&self) -> Option<gpui::Point<Pixels>> {
        let texts = self.0.texts.borrow();
        texts.iter().find_map(|text| {
            let from = text.text().find(ROOM)?;
            let start = text.position_for_index(from)?;
            let end = text.position_for_index(from + ROOM.len())?;
            let high = text.line_height();
            Some(point(
                (start.x + end.x.max(start.x)) / 2.,
                start.y + high / 2.,
            ))
        })
    }

    /// Whether there was something to let go of.
    pub fn clear(&self) -> bool {
        self.0.held.set(None);
        self.0.moved.set(false);
        self.0.to.set(None);
        self.0.from.take().is_some()
    }

    /// What is marked, as it would be written down.
    pub fn words(&self) -> Option<String> {
        let (from, to) = self.ends()?;
        let texts = self.0.texts.borrow();
        let mut out = String::new();
        let mut before: Option<Bounds<Pixels>> = None;
        for (i, text) in texts.iter().enumerate().take(to.0 + 1).skip(from.0) {
            let words = text.text();
            let end = if i == to.0 { to.1 } else { words.len() };
            let start = if i == from.0 { from.1 } else { 0 };
            let part = plain(words.get(start.min(end)..end.min(words.len()))?);
            let now = text.bounds();
            if let Some(before) = before {
                let line = text.line_height();
                out.push_str(if (now.top() - before.top()).abs() < line / 2. {
                    "\t"
                } else if now.top() - before.bottom() > line / 2. {
                    "\n\n"
                } else {
                    "\n"
                });
            }
            before = Some(now);
            out.push_str(&part);
        }
        (!out.trim().is_empty()).then(|| out.trim().to_owned())
    }

    fn ends(&self) -> Option<(Spot, Spot)> {
        let (from, to) = (self.0.from.get()?, self.0.to.get()?);
        (from != to).then(|| (from.min(to), from.max(to)))
    }

    /// What is marked of this text.
    fn of(&self, text: usize, long: usize) -> Option<Range<usize>> {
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
        let texts = self.0.texts.borrow();
        let away =
            |from: Pixels, to: Pixels, at: Pixels| f32::from((from - at).max(at - to)).max(0.);
        let (i, text) = texts.iter().enumerate().min_by(|(_, a), (_, b)| {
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
    pub(crate) fn under(&self, text: TextLayout) -> (impl IntoElement, Rc<Cell<usize>>) {
        let (marks, mine) = (self.clone(), Rc::new(Cell::new(0)));
        let place = mine.clone();
        let ground = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, cx| {
                if !marks.1 {
                    window.set_cursor_style(CursorStyle::IBeam, &hitbox);
                }
                let mut texts = marks.0.texts.borrow_mut();
                place.set(texts.len());
                texts.push(text.clone());
                drop(texts);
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
        mine: Rc<Cell<usize>>,
        change: Rc<dyn Fn(&mut App)>,
    ) -> impl IntoElement {
        let marks = self.clone();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                if marks.0.off.get() {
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
                        if mine == 0 && !e.modifiers.shift && state.clear() {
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
                    if !(e.modifiers.shift && state.0.from.get().is_some()) {
                        state.0.from.set(Some(Spot(mine, from)));
                    }
                    state.0.to.set(Some(Spot(mine, to)));
                    state.0.held.set(Some(mine));
                    state.0.moved.set(from != to);
                    changed(cx);
                });
                let (state, changed) = (marks.clone(), change.clone());
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble || state.0.held.get() != Some(mine) {
                        return;
                    }
                    if e.pressed_button != Some(MouseButton::Left) {
                        state.0.held.set(None);
                        return;
                    }
                    let to = state.near(e.position);
                    if to != state.0.to.get() {
                        state.0.to.set(to);
                        state.0.moved.set(true);
                        changed(cx);
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if e.button != MouseButton::Left
                        || phase != DispatchPhase::Bubble
                        || marks.0.held.get() != Some(mine)
                    {
                        return;
                    }
                    marks.0.held.set(None);
                    // Who marked something pressed nothing.
                    if marks.0.moved.get() {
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
