//! Typing where nothing is being written yet: the canvas, a list of pages, the
//! field's trial. The system's own text input stands behind each, so that a
//! composition, a dead key or an input method begins with its first key and
//! goes on where the words land. Read off the key itself, the first letter
//! would arrive alone and unconverted.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    canvas, App, Bounds, Context, Entity, EntityInputHandler, FocusHandle, InputHandler,
    IntoElement, Pixels, Point, Styled as _, UTF16Selection, WeakEntity, Window,
};
use gpui_component::input::{InputState, TextareaState};

use super::{Place, Shell};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum From {
    Canvas,
    List,
    Trial,
}

/// Where the words land.
#[derive(Clone)]
pub(super) enum Lands {
    Line(Entity<InputState>),
    Lines(Entity<TextareaState>),
}

macro_rules! with {
    ($lands:expr, $cx:expr, |$state:ident, $inner:ident| $body:expr) => {
        match $lands {
            Lands::Line(entity) => entity.update($cx, |$state, $inner| $body),
            Lands::Lines(entity) => entity.update($cx, |$state, $inner| $body),
        }
    };
}

pub(super) struct Typing {
    /// The canvas's own hold on the keyboard. Asking the canvas for it while
    /// drawing would draw the window again with every move of the view.
    canvas: FocusHandle,
    /// Where a composition begun here goes on, until it is over.
    lands: Rc<RefCell<Option<Lands>>>,
    /// The key that is down has a use of its own. Windows sends its character
    /// all the same, which is not to be written.
    pub(super) taken: bool,
}

impl Typing {
    pub(super) fn new(canvas: FocusHandle) -> Self {
        Self {
            canvas,
            lands: Default::default(),
            taken: false,
        }
    }
}

impl Shell {
    /// Puts the system's text input behind whichever of them has the keyboard.
    pub(super) fn catches_typing(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut stands: Vec<(FocusHandle, From)> = Vec::new();
        if self.place == Place::Canvas && self.places.open.is_none() && !self.starting() {
            stands.push((self.typing.canvas.clone(), From::Canvas));
        }
        if let Some((focus, from)) = self.place_takes_typing() {
            stands.push((focus, from));
        }
        let shell = cx.weak_entity();
        let lands = self.typing.lands.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                for (focus, from) in stands {
                    if focus.is_focused(window) {
                        // Nothing begun before outlasts coming back here.
                        lands.borrow_mut().take();
                        let catcher = Catcher {
                            shell: shell.clone(),
                            from,
                            bounds,
                        };
                        window.handle_input(&focus, catcher, cx);
                    }
                }
            },
        )
        .absolute()
        .size_full()
    }

    /// Makes the place words go to, at the first of them.
    fn begin_writing(
        &mut self,
        from: From,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Lands> {
        match from {
            From::Trial => Some(Lands::Line(self.open_trial(window, cx))),
            From::List => self.list_writing(window, cx).map(Lands::Line),
            From::Canvas => Some(self.canvas_writing(window, cx)),
        }
    }
}

struct Catcher {
    shell: WeakEntity<Shell>,
    from: From,
    bounds: Bounds<Pixels>,
}

impl Catcher {
    fn lands(&self, cx: &mut App) -> Option<Lands> {
        self.shell
            .read_with(cx, |shell, _| shell.typing.lands.borrow().clone())
            .ok()
            .flatten()
    }

    fn begin(&self, window: &mut Window, cx: &mut App) -> Option<Lands> {
        let from = self.from;
        self.shell
            .update(cx, |shell, cx| {
                let lands = shell.begin_writing(from, window, cx);
                shell.typing.lands.borrow_mut().clone_from(&lands);
                lands
            })
            .ok()
            .flatten()
    }

    fn over(&self, cx: &mut App) {
        let _ = self
            .shell
            .read_with(cx, |shell, _| shell.typing.lands.borrow_mut().take());
    }
}

impl InputHandler for Catcher {
    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        match self.lands(cx) {
            Some(lands) => with!(lands, cx, |s, cx| s.selected_text_range(
                ignore_disabled_input,
                window,
                cx
            )),
            // An empty place to write in, or an input method refuses it.
            None => Some(UTF16Selection {
                range: 0..0,
                reversed: false,
            }),
        }
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        let lands = self.lands(cx)?;
        with!(lands, cx, |s, cx| s.marked_text_range(window, cx))
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        let lands = self.lands(cx)?;
        with!(lands, cx, |s, cx| s
            .text_for_range(range, adjusted, window, cx))
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lands = match self.lands(cx) {
            Some(lands) => lands,
            None => {
                let taken = self
                    .shell
                    .read_with(cx, |shell, _| shell.typing.taken)
                    .unwrap_or(true);
                // Space and Return are keys of these places, not words.
                if taken || text.trim().is_empty() || text.chars().any(char::is_control) {
                    return;
                }
                let Some(lands) = self.begin(window, cx) else {
                    return;
                };
                lands
            }
        };
        with!(lands, cx, |s, cx| s
            .replace_text_in_range(range, text, window, cx));
        self.over(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lands = match self.lands(cx) {
            Some(lands) => lands,
            None if text.is_empty() => return,
            None => match self.begin(window, cx) {
                Some(lands) => lands,
                None => return,
            },
        };
        with!(lands, cx, |s, cx| s.replace_and_mark_text_in_range(
            range, text, selected, window, cx
        ));
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(lands) = self.lands(cx) {
            with!(lands, cx, |s, cx| s.unmark_text(window, cx));
        }
        self.over(cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        let lands = self.lands(cx)?;
        let bounds = self.bounds;
        with!(lands, cx, |s, cx| s
            .bounds_for_range(range, bounds, window, cx))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<usize> {
        None
    }

    // The keys of the canvas and of a list come first; what they leave is
    // written.
    fn prefers_ime_for_printable_keys(&mut self, _: &mut Window, _: &mut App) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use gpui::InputHandler as _;

    use super::{Catcher, From};

    // A fault here shows only to whoever types through an input method, as a
    // first letter left in Latin.
    #[test]
    fn a_composition_begun_on_the_canvas_lands_whole_in_the_field() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.update(|s, w, cx| s.focus_canvas(w, cx))?;
            let shell = b.shell.downgrade();
            let mut catcher = Catcher {
                shell,
                from: From::Canvas,
                bounds: Default::default(),
            };
            // A key the canvas took is not written, and Windows sends its
            // character all the same.
            b.update(|s, _, _| s.typing.taken = true)?;
            b.cx.update_window(b.window, |_, w, cx| {
                catcher.replace_text_in_range(None, "-", w, cx);
                assert!(catcher.marked_text_range(w, cx).is_none());
                catcher.replace_and_mark_text_in_range(None, "n", None, w, cx);
                catcher.replace_and_mark_text_in_range(None, "に", None, w, cx);
                assert!(catcher.marked_text_range(w, cx).is_some());
                catcher.replace_text_in_range(None, "日本", w, cx);
                assert!(catcher.marked_text_range(w, cx).is_none());
            })?;
            let written = b.update(|s, _, cx| s.field.input.read(cx).value().to_string())?;
            assert_eq!(written, "日本");
            Ok(())
        })
    }
}
