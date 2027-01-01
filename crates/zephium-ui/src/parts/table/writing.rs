//! Writing in a cell: the field that stands on it, what its keys do, and how
//! what is written gets into the table.

use gpui::{
    AppContext as _, Context, Div, Entity, Focusable as _, InteractiveElement, KeyDownEvent,
    Subscription, Window,
};
use gpui_component::input::{
    Enter, Escape, IndentInline, InputEvent, MoveDown, MoveLeft, MoveRight, MoveUp, OutdentInline,
    TextareaState,
};

use super::data::tidy;
use super::{Nav, Pos, Table};

pub(super) struct Writing {
    pub at: Pos,
    pub input: Entity<TextareaState>,
    /// What the cell held as the person saw it when they began.
    started: String,
    /// Begun by typing over the cell, so the arrows move on from it as they do
    /// between cells.
    quick: bool,
    _heard: Subscription,
}

impl Table {
    /// Writes in a cell: after what it holds, or in its place with what was
    /// typed.
    pub(super) fn begin(
        &mut self,
        at: Pos,
        typed: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit(window, cx);
        let at = self.clamp(at);
        let started = self.value(at).to_owned();
        let quick = typed.is_some();
        let words = typed.unwrap_or_else(|| started.clone());
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
        });
        input.update(cx, |input, cx| {
            // Put in this way so that the caret stands after them.
            input.replace(words, window, cx);
            input.focus(window, cx);
        });
        let heard = cx.subscribe_in(&input, window, |table, input, event, window, cx| {
            if table.writing.as_ref().is_none_or(|w| w.input != *input) {
                return;
            }
            match event {
                InputEvent::Change => {
                    // Scrolled away, the cell comes back as it is written in.
                    if let Some(writing) = &table.writing {
                        table.reveal(writing.at);
                    }
                    cx.notify();
                }
                InputEvent::Blur => table.commit(window, cx),
                _ => {}
            }
        });
        self.writing = Some(Writing {
            at,
            input,
            started,
            quick,
            _heard: heard,
        });
        self.chosen = Some((at, at));
        self.reveal(at);
        cx.notify();
    }

    /// Puts what is written into its cell and ends the writing.
    pub fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = self.writing.take() else {
            return;
        };
        let words = tidy(&writing.input.read(cx).value());
        if writing.input.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
        // Left as it was found, it keeps what came from elsewhere meanwhile.
        if words != writing.started
            && let Some(step) = self.put(writing.at, words)
        {
            self.change(vec![step], cx);
        }
        cx.notify();
    }

    /// Ends the writing and leaves the cell as it is.
    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = self.writing.take() else {
            return;
        };
        if writing.input.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Ends the writing and moves on as the key that ended it says.
    fn finish(&mut self, then: Option<Nav>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.writing.as_ref().map(|writing| writing.at) else {
            return;
        };
        self.commit(window, cx);
        window.focus(&self.focus, cx);
        let Pos { line, column } = at;
        match then {
            Some(Nav::Down) => {
                let column = self.home.take().unwrap_or(column);
                let line = (line + 1).min(self.data.rows.len());
                self.go(Pos { line, column }, false, cx);
            }
            Some(Nav::Next | Nav::Previous) => {
                self.chosen = Some((at, at));
                self.tab(then == Some(Nav::Next), cx);
            }
            Some(nav) => {
                self.home = None;
                let (line, column) = match nav {
                    Nav::Up => (line.saturating_sub(1), column),
                    Nav::Left => (line, column.saturating_sub(1)),
                    Nav::Right => (line, column + 1),
                    _ => (line, column),
                };
                self.go(Pos { line, column }, false, cx);
            }
            None => {}
        }
    }

    /// A value that came from elsewhere shows in a field nobody has changed.
    pub(super) fn follow_value(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = &self.writing else {
            return;
        };
        let now = self.value(writing.at).to_owned();
        if now == writing.started || writing.input.read(cx).value() != writing.started.as_str() {
            return;
        }
        let input = writing.input.clone();
        input.update(cx, |input, cx| {
            input.set_value(String::new(), window, cx);
            input.replace(now.clone(), window, cx);
        });
        if let Some(writing) = &mut self.writing {
            writing.started = now;
        }
    }

    /// The keys of the field, taken before the field itself has them.
    pub(super) fn field_keys(&self, el: Div, quick: bool, cx: &mut Context<Self>) -> Div {
        let el = el
            .capture_action(cx.listener(|table, enter: &Enter, window, cx| {
                cx.stop_propagation();
                let then = if enter.secondary {
                    None
                } else if enter.shift {
                    Some(Nav::Up)
                } else {
                    Some(Nav::Down)
                };
                table.finish(then, window, cx);
            }))
            .capture_action(cx.listener(|table, _: &Escape, window, cx| {
                cx.stop_propagation();
                table.cancel(window, cx);
            }))
            .capture_action(cx.listener(|table, _: &IndentInline, window, cx| {
                cx.stop_propagation();
                table.finish(Some(Nav::Next), window, cx);
            }))
            .capture_action(cx.listener(|table, _: &OutdentInline, window, cx| {
                cx.stop_propagation();
                table.finish(Some(Nav::Previous), window, cx);
            }))
            .capture_key_down(cx.listener(|table, event: &KeyDownEvent, window, cx| {
                let keys = &event.keystroke;
                if keys.key == "enter" && keys.modifiers.alt {
                    cx.stop_propagation();
                    if let Some(input) = table.writing.as_ref().map(|w| w.input.clone()) {
                        input.update(cx, |input, cx| input.replace("\n", window, cx));
                        cx.notify();
                    }
                }
            }));
        if !quick {
            return el;
        }
        el.capture_action(cx.listener(|table, _: &MoveUp, window, cx| {
            cx.stop_propagation();
            table.finish(Some(Nav::Up), window, cx);
        }))
        .capture_action(cx.listener(|table, _: &MoveDown, window, cx| {
            cx.stop_propagation();
            table.finish(Some(Nav::Down), window, cx);
        }))
        .capture_action(cx.listener(|table, _: &MoveLeft, window, cx| {
            cx.stop_propagation();
            table.finish(Some(Nav::Left), window, cx);
        }))
        .capture_action(cx.listener(|table, _: &MoveRight, window, cx| {
            cx.stop_propagation();
            table.finish(Some(Nav::Right), window, cx);
        }))
    }

    pub(super) fn quick(&self) -> bool {
        self.writing.as_ref().is_some_and(|writing| writing.quick)
    }
}
