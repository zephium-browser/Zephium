use gpui::{prelude::*, *};
use std::ops::Range;

pub struct Address {
    pub focus: FocusHandle,
    pub text: String,
    committed: String,
    selection: Range<usize>,
    marked: Option<Range<usize>>,
}

impl Address {
    pub fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            text: String::new(),
            committed: String::new(),
            selection: 0..0,
            marked: None,
        }
    }

    pub fn displayed(&self, window: &Window) -> &str {
        if self.focus.is_focused(window) {
            &self.text
        } else {
            &self.committed
        }
    }

    pub fn commit(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.committed = url.to_owned();
        if !self.focus.is_focused(window) {
            self.select(window, cx);
        }
    }

    pub fn select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text = self.committed.clone();
        self.marked = None;
        self.selection = 0..self.text.len();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn utf16(&self, r: Range<usize>) -> Range<usize> {
        let offset = |i| self.text[..i].encode_utf16().count();
        offset(r.start)..offset(r.end)
    }

    fn bytes(&self, r: Range<usize>) -> Range<usize> {
        let offset = |i| {
            let mut n = 0;
            for (byte, c) in self.text.char_indices() {
                if n >= i {
                    return byte;
                }
                n += c.len_utf16();
            }
            self.text.len()
        };
        offset(r.start)..offset(r.end.max(r.start))
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let command = if cfg!(target_os = "macos") {
            k.modifiers.platform
        } else {
            k.modifiers.control
        };
        let at = self.selection.start;
        let end = self.selection.end;
        let prior = self.text[..at]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = end + self.text[end..].chars().next().map_or(0, char::len_utf8);
        match k.key.as_str() {
            "a" if command => self.selection = 0..self.text.len(),
            "c" if command => cx.write_to_clipboard(ClipboardItem::new_string(
                self.text[self.selection.clone()].into(),
            )),
            "v" if command => {
                if let Some(item) = cx.read_from_clipboard() {
                    self.paste(item, window, cx);
                }
            }
            "backspace" | "delete" => {
                if at == end {
                    self.selection = if k.key == "delete" {
                        at..next
                    } else {
                        prior..end
                    };
                }
                self.replace_text_in_range(None, "", window, cx);
            }
            "left" | "right" | "home" | "end" => {
                let i = match k.key.as_str() {
                    "home" => 0,
                    "end" => self.text.len(),
                    "left" if at == end => prior,
                    "left" => at,
                    _ if at == end => next,
                    _ => end,
                };
                self.selection = i..i;
            }
            _ => return,
        }
        cx.stop_propagation();
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
}

impl EntityInputHandler for Address {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.bytes(r);
        *actual = Some(self.utf16(range.clone()));
        Some(self.text[range].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16(self.selection.clone()),
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|r| self.utf16(r))
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = r
            .map(|r| self.bytes(r))
            .or_else(|| self.marked.clone())
            .unwrap_or(self.selection.clone());
        if self.text.len() - range.len() + s.len() > 8192 || s.contains(char::is_control) {
            return;
        }
        let end = range.start + s.len();
        self.text.replace_range(range, s);
        self.selection = end..end;
        self.marked = None;
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        selected: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = r
            .clone()
            .map(|r| self.bytes(r))
            .or_else(|| self.marked.clone())
            .unwrap_or(self.selection.clone());
        if self.text.len() - at.len() + s.len() > 8192 || s.contains(char::is_control) {
            return;
        }
        self.replace_text_in_range(r, s, w, cx);
        self.marked = Some(at.start..at.start + s.len());
        if let Some(selected) = selected {
            let base = self.utf16(at.start..at.start).start;
            self.selection =
                self.bytes(base.saturating_add(selected.start)..base.saturating_add(selected.end));
        }
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        b: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(b)
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for Address {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = cx.entity();
        let focus = self.focus.clone();
        let active = focus.is_focused(window);
        let text = self.displayed(window);
        let span = if active { self.selection.clone() } else { 0..0 };
        div()
            .id("address")
            .track_focus(&self.focus)
            .role(Role::TextInput)
            .aria_label("Address")
            .flex()
            .items_center()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(36.))
            .px_3()
            .rounded_lg()
            .bg(rgb(0xffffff))
            .border_1()
            .border_color(rgb(if active { 0x537bda } else { 0xdde1e7 }))
            .cursor_text()
            .whitespace_nowrap()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, w, cx| {
                    this.focus.focus(w, cx);
                    this.select(w, cx);
                }),
            )
            .on_key_down(cx.listener(Self::key))
            .child(text[..span.start].to_owned())
            .when(active, |row| {
                row.child(
                    div()
                        .bg(rgb(0xcddfff))
                        .min_w(px(1.))
                        .h(px(19.))
                        .child(text[span.clone()].to_owned()),
                )
            })
            .child(text[span.end..].to_owned())
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, w, cx| {
                        w.handle_input(&focus, ElementInputHandler::new(b, field), cx)
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}
