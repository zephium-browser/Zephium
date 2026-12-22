use super::super::act;
use super::*;
use gpui::StyledImage;
use gpui::{
    div, prelude::FluentBuilder as _, Animation, AnimationExt as _, AnyElement, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Pixels, StatefulInteractiveElement, Styled,
};
use zephium_ui::{
    parts::{inline, place, Button, ButtonKind, ButtonSize, Check, Checked, Typed as _},
    sign::Sign,
    tokens::{motion, radius, size, space, text, ActiveLook as _},
};

fn button(key: &'static str, label: &'static str) -> Button {
    Button::new(key, label)
        .size(ButtonSize::Small)
        .kind(ButtonKind::Bare)
}
impl Shell {
    /// The notes, beside the page or in the middle of the window.
    pub(in crate::shell::places) fn render_books(
        &mut self,
        width: Pixels,
        side: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        if self.places.books.watching.is_none() {
            self.watch_notes(w, cx)
        }
        if !self.places.books.loaded && self.places.books.listing.is_none() {
            let b = &self.places.books;
            if b.opening.is_none()
                && b.saving.is_none()
                && let Some(d) = b.doc.as_ref().filter(|d| !d.dirty)
            {
                let id = d.summary.id.clone();
                let list = b.menu;
                self.read_note(Call::Get { id }, w, cx);
                self.places.books.menu = list;
            }
            self.list_notes(false, w, cx);
        }
        if self.places.books.folder.is_none() {
            let query = self.line("Find a note, or start one", Self::note_enter, w, cx);
            if self.places.books.search != query.read(cx).value().as_ref() {
                self.places.books.search = query.read(cx).value().to_string();
                self.list_notes(false, w, cx);
            }
        }
        let folded = side || place::narrow(width);
        if !side {
            self.first_note(w, cx);
        }
        let list = !folded || self.places.books.menu || self.places.books.doc.is_none();
        let mut folder = self.folder_line(w, cx);
        let keyboard = self
            .places
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let list = list.then(|| self.note_list(side, w, cx));
        // Where the list is not on screen, the name is asked over the note.
        let over = folder.take_if(|_| list.is_none());
        let note = (!folded || list.is_none()).then(|| {
            let b = &self.places.books;
            let body = match &b.doc {
                Some(d) => {
                    let list = gpui::list(
                        d.list.clone(),
                        cx.processor(move |s, i, w, cx| {
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .items_center()
                                .px(if side { space::s8() } else { space::s16() })
                                .child(s.book_row(i, w, cx))
                                .children(s.under_note(i, cx))
                                .into_any_element()
                        }),
                    )
                    .size_full();
                    div().flex_1().min_h_0().child(list).into_any_element()
                }
                None => self.empty_note(cx),
            };
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .gap(space::s4())
                .child(self.note_head(side, folded, cx))
                .children(over)
                .children(self.note_trouble(cx))
                .child(body)
        });
        // Trouble with the list itself has no note to stand over.
        let trouble = note.is_none().then(|| self.note_trouble(cx)).flatten();
        let content = div()
            .flex()
            .h_full()
            .w_full()
            .min_w_0()
            .max_w(if side {
                width - space::s8() * 2.
            } else {
                place::content_width(width)
            })
            .gap(space::s32())
            .children(list.map(|el| {
                div()
                    .flex()
                    .flex_col()
                    .h_full()
                    .flex_none()
                    .when(folded, |el| el.w_full())
                    .when(!folded, |el| el.w(size::sidebar()))
                    .children(folder)
                    .children(trouble)
                    .child(div().flex_1().min_h_0().child(el))
            }))
            .children(note);
        div()
            .flex()
            .justify_center()
            .size_full()
            .px(if side {
                space::s8()
            } else {
                place::inset(width)
            })
            .step(text::body())
            .text_color(look.ink.primary)
            .child(content)
            .id("notes")
            .key_context("Place")
            .track_focus(&keyboard)
            .on_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, w, cx| {
                if keyboard.is_focused(w) && s.note_key(e, folded, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, w, cx| {
                let k = &e.keystroke;
                match k.key.as_str() {
                    "f" if k.modifiers.secondary(cx) => {
                        let b = &mut s.places.books;
                        b.menu = true;
                        b.end_folder(&mut s.places.line);
                        s.line("Find a note, or start one", Self::note_enter, w, cx);
                        s.focus_line(w, cx)
                    }
                    "escape" if s.places.books.folder.is_some() => {
                        s.places.books.end_folder(&mut s.places.line);
                        s.focus_place(w, cx)
                    }
                    "escape" if folded && !s.places.books.menu => s.show_notes(w, cx),
                    "escape" if s.places.books.trash || s.places.books.mentions.is_some() => {
                        s.show_notes(w, cx)
                    }
                    "f10" if k.modifiers.shift => {
                        if let Some(id) = s.places.books.current_note() {
                            let at = w.mouse_position();
                            s.open_menu(crate::shell::menu::Subject::Note(id), at, w, cx);
                        }
                    }
                    _ => return,
                }
                w.prevent_default();
                cx.stop_propagation();
                cx.notify()
            }))
            .into_any_element()
    }

    /// The room under the last line, where a press goes on writing.
    fn under_note(&self, row: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let d = self.places.books.doc.as_ref()?;
        (row + 1 == d.body.lines_len()).then(|| {
            div()
                .id("under-note")
                .w_full()
                .max_w(Self::note_width())
                .h(size::menu_wide())
                .cursor_text()
                .on_click(cx.listener(move |s, _, w, cx| s.write_on(w, cx)))
                .into_any_element()
        })
    }

    fn write_on(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.places.books.doc else {
            return;
        };
        let mut row = d.body.lines_len() - 1;
        if self.stands_alone(row)
            && let Some(d) = &mut self.places.books.doc
        {
            let end = d.body.len();
            if d.change(end..end, "\n", false) {
                row += 1;
            }
        }
        self.paragraph(row, usize::MAX, w, cx);
    }

    /// In the middle a note is always open where there is one.
    fn first_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let b = &self.places.books;
        let free = b.loaded
            && b.doc.is_none()
            && b.opening.is_none()
            && b.error.is_none()
            && !b.trash
            && b.mentions.is_none();
        let first = b.items.iter().find(|n| n.editable && free);
        if let Some(id) = first.map(|n| n.id.clone()) {
            let list = b.menu;
            self.read_note(Call::Get { id }, w, cx);
            self.places.books.menu = list;
        }
    }

    fn note_key(
        &mut self,
        e: &gpui::KeyDownEvent,
        folded: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        if k.modifiers.modified() {
            return false;
        }
        let list = !folded || self.places.books.menu;
        match k.key.as_str() {
            "up" if list => self.note_move(-1, cx),
            "down" if list => self.note_move(1, cx),
            "n" => self.start_note("", w, cx),
            "/" if list => self.focus_line(w, cx),
            "enter" => {
                let cursor = self.places.cursor.filter(|_| list);
                let open = self.places.books.current_note();
                if let Some(id) = cursor.filter(|id| folded || Some(*id) != open) {
                    self.read_note(Call::Get { id: id.to_string() }, w, cx);
                } else if let Some(d) = &self.places.books.doc {
                    self.paragraph(d.row, usize::MAX, w, cx);
                }
            }
            _ => return false,
        }
        true
    }

    fn page_name(&self, url: &str) -> Option<gpui::SharedString> {
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return None;
        }
        self.cards()
            .iter()
            .find(|c| self.store.address(c.id) == Some(url) && !c.title.is_empty())
            .map(|page| page.title.to_string().into())
    }
    /// A line that is nothing but a page.
    pub(super) fn lone_page(&self, line: &str) -> Option<(String, Option<p::CardId>)> {
        let line = line.trim();
        if let Some(url) = line.strip_prefix('<').and_then(|l| l.strip_suffix('>')) {
            if !p::valid_url(url) || !url.starts_with("http") {
                return None;
            }
            let mut cards = self.cards().iter();
            let card = cards.find(|c| self.store.address(c.id) == Some(url));
            return Some((url.to_owned(), card.map(|c| c.id)));
        }
        let id = line
            .strip_prefix('[')?
            .strip_suffix(')')?
            .rsplit_once("](page:")
            .and_then(|(_, id)| p::CardId::parse(id))?;
        let url = self.store.address(id)?;
        Some((url.to_owned(), Some(id)))
    }
    fn book_row(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let Some(d) = &self.places.books.doc else {
            return div().into_any_element();
        };
        if row >= d.body.lines_len() {
            return div().into_any_element();
        }
        let source = d
            .prose
            .get(&row)
            .map(|p| p.source.clone())
            .unwrap_or_else(|| gpui::SharedString::from(d.body.slice_line(row).to_string()));
        let code = d.in_code(row) || source.starts_with("```");
        if !code
            && let Some((_, data)) = source
                .strip_prefix("![")
                .and_then(|s| s.strip_suffix(')'))
                .and_then(|s| s.split_once("](data:image/"))
                .and_then(|(_, s)| s.split_once(";base64,"))
        {
            let mut slot = div().w_full().h(size::menu_wide());
            if let Some(pic) = d.images.get(&row) {
                if let Some(img) = pic.image.clone() {
                    slot = slot.child(
                        gpui::img(img)
                            .size_full()
                            .object_fit(gpui::ObjectFit::Contain),
                    );
                }
            } else if let Some(d) = &mut self.places.books.doc {
                if d.images.len() >= 8 {
                    d.images.pop_first();
                }
                let data = data.to_owned();
                let decode = cx.background_executor().spawn(async move {
                    use base64::Engine as _;
                    let bytes = base64::engine::general_purpose::STANDARD
                        .decode(data)
                        .ok()?;
                    crate::media::decode(&bytes, 1024).map(std::sync::Arc::new)
                });
                let task = cx.spawn(async move |weak, cx| {
                    let image = decode.await;
                    let _ = weak.update(cx, |s, cx| {
                        if let Some(pic) = s
                            .places
                            .books
                            .doc
                            .as_mut()
                            .and_then(|d| d.images.get_mut(&row))
                        {
                            pic.image = image;
                            cx.notify()
                        }
                    });
                });
                d.images.insert(
                    row,
                    Picture {
                        image: None,
                        _task: task,
                    },
                );
            }
            return slot.into_any_element();
        }
        if !code
            && !(d.row == row && d.input.is_some())
            && let Some((url, card)) = self.lone_page(&source)
        {
            return div()
                .w_full()
                .max_w(Self::note_width())
                .child(self.page_in_note(row, &url, card, cx))
                .into_any_element();
        }
        let step = if code {
            text::reading()
        } else {
            super::super::super::note::note_step(&source)
        };
        let active = d.row == row && d.input.is_some();
        let short = !active && (source.is_empty() || source == "---");
        let mut line = div()
            .id(("paragraph", row))
            .w_full()
            .when(
                !source.starts_with('|') && !source.starts_with("!["),
                |el| el.max_w(Self::note_width()),
            )
            .when(!short, |el| el.min_h(step.line).py(space::s2()).step(step))
            .when(short, |el| el.h(space::s8()))
            .when(source.starts_with("## "), |el| {
                el.pt(space::s8()).pb(space::s4())
            })
            .when(source.starts_with("# "), |el| el.pb(space::s8()));
        if code {
            line = line
                .bg(look.fill.quiet)
                .px(space::s8())
                .font_family(zephium_ui::look::text::mono());
            if !active {
                return line
                    .child(if source.starts_with("```") {
                        String::new()
                    } else {
                        source.to_string()
                    })
                    .cursor_text()
                    .on_click(cx.listener(move |s, _, w, cx| s.paragraph(row, usize::MAX, w, cx)))
                    .into_any_element();
            }
        }
        if d.row == row
            && let Some((field, _)) = &d.input
        {
            let marker = if code { "" } else { commands::marker(&source) };
            inline::quiet_prefix(field, marker.len(), look.ink.tertiary, cx);
            if marker == "> " {
                line = line
                    .border_l_2()
                    .pl(space::s12())
                    .border_color(look.ink.faint)
                    .text_color(look.ink.secondary);
            } else if !marker.is_empty() && !marker.starts_with('#') {
                line = line.pl(space::s8());
            }
            if source.contains("<http") {
                field.update(cx, |v, cx| {
                    inline::page_names(v, |url| self.page_name(url), cx)
                });
                if let Some((url, _)) = source.strip_prefix('<').and_then(|v| v.split_once('>'))
                    && let Some(title) = self.page_name(url)
                {
                    let lead = self.site_lead(url, &title).draw(look.ink.secondary, &look);
                    line = line
                        .relative()
                        .pl(size::icon_m() + space::s8())
                        .child(div().absolute().left_0().top(space::s6()).child(lead));
                }
            }
            let target = field.clone();
            let input = field.read(cx);
            let range = input.selected_range();
            if !range.is_empty() {
                let mut tools = div().flex().gap(space::s4());
                for (id, name, left, right) in [
                    ("strong", "Bold", "**", "**"),
                    ("em", "Italic", "*", "*"),
                    ("strike", "Strike", "~~", "~~"),
                    ("code", "Code", "`", "`"),
                    ("link", "Link", "[", "](https://)"),
                ] {
                    let selected = range.clone();
                    let f = field.clone();
                    tools = tools.child(button(id, name).on_press(act(cx, move |_, w, cx| {
                        format_selection(&f, selected.clone(), left, right, w, cx)
                    })));
                }
                if let Some(g) = input.prepaint_caret_geometry() {
                    let at = gpui::point(
                        g.cursor_bounds().left() - space::s8(),
                        g.cursor_bounds().top()
                            + g.scroll_offset().y
                            + g.line_height()
                            + space::s4(),
                    );
                    let tools = self.popped(cx).child(tools);
                    let tools = if self.reduce() {
                        tools.into_any_element()
                    } else {
                        tools
                            .with_animation(
                                ("selection", row),
                                Animation::new(motion::menu_seen()),
                                |el, t| el.opacity(t).mt(space::s4() * (1. - t)),
                            )
                            .into_any_element()
                    };
                    line = line.child(
                        gpui::deferred(
                            gpui::anchored()
                                .position(at)
                                .snap_to_window_with_margin(space::s8())
                                .child(tools),
                        )
                        .with_priority(1),
                    );
                }
            }
            let editor = move |step| {
                let target = target.clone();
                inline::paragraph(&target.clone(), step, move |text, w, cx| {
                    if text.len() <= MAX_NOTE_BYTES {
                        target.update(cx, |input, cx| input.replace(paste(&text), w, cx))
                    }
                })
                .into_any_element()
            };
            // Bound actions run before key capture. The field's own undo would
            // report its local replay as a new document edit.
            line = line
                .capture_action(cx.listener(|s, _: &inline::Undo, w, cx| s.undo_paragraph(w, cx)))
                .capture_action(cx.listener(|s, _: &inline::Redo, w, cx| s.redo_paragraph(w, cx)))
                .capture_action(cx.listener(|s, _: &inline::Paste, w, cx| s.paste_picture(w, cx)))
                .capture_key_down(cx.listener(Self::paragraph_key));
            if d.growing && step.size > text::reading().size && !self.reduce() {
                line = line.child(div().with_animation(
                    ("grow-heading", row),
                    Animation::new(motion::open()),
                    move |el, t| {
                        let mut scaled = step;
                        let base = text::reading();
                        scaled.size = base.size + (step.size - base.size) * t;
                        scaled.line = base.line + (step.line - base.line) * t;
                        el.child(editor(scaled))
                    },
                ));
            } else {
                line = line.child(editor(step))
            }
            let typed = input.value();
            if !code
                && let Some(prefix) = typed.get(..input.cursor())
                && (commands::slash(&typed, input.cursor()).is_some() || prefix.ends_with('@'))
            {
                let mut choices = div()
                    .id("pieces")
                    .track_scroll(&d.choices)
                    .w(size::menu_wide())
                    .max_h(size::menu_row() * 7.5)
                    .overflow_y_scroll();
                let reference = prefix.ends_with('@');
                let items = if reference {
                    self.pieces()
                } else {
                    commands::matching(&prefix[1..])
                        .into_iter()
                        .map(|(a, b)| (a.to_owned(), "", b.to_owned()))
                        .collect::<Vec<_>>()
                };
                if !reference && !items.is_empty() {
                    line = line
                        .capture_action(cx.listener(|s, _: &inline::Enter, w, cx| {
                            s.slash_key("enter", w, cx);
                        }))
                        .capture_action(cx.listener(|s, _: &inline::Indent, w, cx| {
                            s.slash_key("tab", w, cx);
                        }))
                        .capture_action(cx.listener(|s, _: &inline::MoveUp, w, cx| {
                            s.slash_key("up", w, cx);
                        }))
                        .capture_action(cx.listener(|s, _: &inline::MoveDown, w, cx| {
                            s.slash_key("down", w, cx);
                        }));
                }
                let choice = d.choice % items.len().max(1);
                let none = items.is_empty();
                for (i, (name, kind, mark)) in items.into_iter().enumerate() {
                    choices = choices.child(
                        div()
                            .id(("piece", i))
                            .flex()
                            .items_center()
                            .gap(space::s8())
                            .h(size::menu_row())
                            .px(space::s8())
                            .rounded(radius::row())
                            .when(!reference && i == choice, |el| el.bg(look.fill.quiet_on))
                            .cursor_pointer()
                            .step(text::body())
                            .text_color(look.ink.primary)
                            .hover(|el| el.bg(look.fill.quiet))
                            .when(!kind.is_empty(), |el| el.child(Self::piece_glyph(kind, cx)))
                            .child(div().min_w_0().one_line().child(name))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if reference {
                                    s.insert_piece(&mark, w, cx)
                                } else {
                                    s.apply_block(&mark, true, w, cx)
                                }
                            })),
                    );
                }
                if let Some(g) = input.prepaint_caret_geometry().filter(|_| !none) {
                    let caret = g.cursor_bounds();
                    let at = gpui::point(
                        caret.left() - space::s8(),
                        caret.top() + g.scroll_offset().y + g.line_height() + space::s4(),
                    );
                    let choices = self.popped(cx).child(choices);
                    line = line.child(
                        gpui::deferred(
                            gpui::anchored()
                                .position(at)
                                .snap_to_window_with_margin(space::s8())
                                .child(choices),
                        )
                        .with_priority(1),
                    );
                }
            }
            return line.into_any_element();
        }
        let check = source.starts_with("- [ ] ") || source.starts_with("- [x] ");
        let quote = source.starts_with("> ");
        let bullet = source.starts_with("- ") || source.starts_with("* ");
        let number = commands::number(&source);
        let body = if let Some(prefix) = number {
            &source[prefix.len()..]
        } else if check {
            &source[6..]
        } else {
            source
                .strip_prefix("> ")
                .or_else(|| source.strip_prefix("- "))
                .or_else(|| source.strip_prefix("* "))
                .unwrap_or(&source)
        };
        if source == "---" {
            line = line.child(
                div()
                    .mt(space::s4())
                    .border_t_1()
                    .border_color(look.ink.faint),
            )
        } else if !source.is_empty() {
            let prose = |el: gpui::Stateful<gpui::Div>, styled: gpui::StyledText| {
                el.child(styled)
                    .cursor_text()
                    .on_click(cx.listener(move |s, _, w, cx| s.paragraph(row, usize::MAX, w, cx)))
                    .into_any_element()
            };
            if let Some(saved) = d.prose.get(&row) {
                return prose(
                    line,
                    gpui::StyledText::new(saved.plain.clone()).with_highlights(saved.spans.clone()),
                );
            }
            let mut plain = String::new();
            let mut spans = vec![];
            let mut links = vec![];
            let mut ranges = vec![];
            let mut task = None;
            let mut lead = None;
            for mut run in zephium_host::product::paragraph(body) {
                if let Some(url) = run.link.as_deref().filter(|v| *v == run.text)
                    && let Some(title) = self.page_name(url)
                {
                    run.text = title.to_string();
                    if plain.is_empty() {
                        lead = Some(self.site_lead(url, &run.text))
                    }
                }
                let start = plain.len();
                plain.push_str(&run.text);
                let range = start..plain.len();
                let mut style = gpui::HighlightStyle {
                    strikethrough: run.strike.then_some(gpui::StrikethroughStyle {
                        thickness: zephium_ui::tokens::line::edge(),
                        color: None,
                    }),
                    font_weight: run.bold.then_some(FontWeight::BOLD),
                    font_style: run.italic.then_some(gpui::FontStyle::Italic),
                    background_color: run.code.then_some(look.fill.quiet),
                    ..Default::default()
                };
                if let Some(target) = run.link {
                    if run.picture
                        && let Some(id) = target.strip_prefix("image:").and_then(p::CardId::parse)
                        && let Some(image) = self.board.borrow().media.picture(id)
                    {
                        line = line.child(
                            gpui::img(image)
                                .w_full()
                                .h(size::menu_wide())
                                .object_fit(gpui::ObjectFit::Contain),
                        );
                    }
                    if let Some(id) = target.strip_prefix("task:").and_then(ResourceId::parse) {
                        task = Some(id);
                    }
                    links.push(target);
                    ranges.push(range.clone());
                    style.underline = Some(gpui::UnderlineStyle {
                        thickness: zephium_ui::tokens::line::edge(),
                        ..Default::default()
                    });
                }
                if !range.is_empty() {
                    spans.push((range, style));
                }
            }
            let plain = gpui::SharedString::from(plain);
            if links.is_empty() && number.is_none() && !check && !quote && !bullet {
                if source.len() <= 2048
                    && spans.len() <= 16
                    && spans
                        .iter()
                        .all(|(_, style)| style.background_color.is_none())
                    && let Some(d) = &mut self.places.books.doc
                {
                    if d.prose.len() >= 64 {
                        d.prose.retain(|i, _| i.abs_diff(row) < 32);
                    }
                    d.prose.insert(
                        row,
                        Prose {
                            source: source.clone(),
                            plain: plain.clone(),
                            spans: spans.clone(),
                        },
                    );
                }
                return prose(line, gpui::StyledText::new(plain).with_highlights(spans));
            }
            let styled = gpui::StyledText::new(plain).with_highlights(spans);
            let weak = cx.weak_entity();
            let text = gpui::InteractiveText::new(("words", row), styled).on_click(
                ranges,
                move |i, w, cx| {
                    if let Some(url) = links.get(i) {
                        let _ = weak.update(cx, |s, cx| s.reference(url, w, cx));
                        cx.stop_propagation()
                    }
                },
            );
            let mut words = div()
                .group("check-line")
                .flex()
                .gap(space::s8())
                .when(quote, |el| {
                    el.border_l_2()
                        .pl(space::s12())
                        .border_color(look.ink.faint)
                        .text_color(look.ink.secondary)
                });
            if check {
                let done = task
                    .and_then(|id| self.places_task(id))
                    .map_or(source.starts_with("- [x] "), |t| {
                        t.state == super::super::TaskState::Done
                    });
                let toggle = act(cx, move |s, _, cx| {
                    cx.stop_propagation();
                    if let Some(d) = &mut s.places.books.doc {
                        d.checked = (!done).then_some(row);
                    }
                    if let Some(id) = task {
                        return s.tick_task(id, done, cx);
                    }
                    if let Some(d) = &mut s.places.books.doc {
                        let at = d.body.line_start_offset(row) + 3;
                        if at < d.body.len() {
                            d.change(at..at + 1, if done { " " } else { "x" }, false);
                            s.save_note(cx);
                            cx.notify()
                        }
                    }
                });
                let mark = Check::new(
                    ("check", row),
                    body.to_owned(),
                    if done { Checked::Yes } else { Checked::No },
                )
                .bare()
                .in_list()
                .on_change(move |_, w, cx| toggle(w, cx));
                let side = size::control_s() - space::s8();
                let mark = if done && d.checked == Some(row) && !self.reduce() {
                    div()
                        .size(side)
                        .child(div().overflow_hidden().h(side).child(mark).with_animation(
                            ("ink-check", row),
                            Animation::new(motion::menu_seen()),
                            move |el, t| el.w(side * t),
                        ))
                        .into_any_element()
                } else {
                    mark.into_any_element()
                };
                words = words.child(
                    div()
                        .flex_none()
                        .flex()
                        .h(step.line)
                        .items_center()
                        .child(mark),
                );
            } else if let Some(n) = number {
                words = words.child(n.trim_end().to_owned())
            } else if bullet {
                words = words.child("•")
            }
            words = words.children(lead.map(|l| l.draw(look.ink.secondary, &look)));
            words = words.child(div().flex_1().min_w_0().child(text));
            if check {
                if let Some(id) = task {
                    let state = self.places_task(id).map(|t| t.state);
                    use super::super::TaskState;
                    let (sign, name) = match state {
                        Some(TaskState::Stopped) => (Sign::Close, "Open stopped task"),
                        Some(TaskState::Running) => (Sign::Play, "Open running task"),
                        Some(TaskState::Waiting) => (Sign::Clock, "Open waiting task"),
                        Some(TaskState::Failed) => (Sign::NeedsYou, "Open failed task"),
                        Some(TaskState::Paused) => (Sign::Pause, "Open paused task"),
                        Some(TaskState::Done) => (Sign::Done, "Open completed task"),
                        None => (Sign::Info, "Task unavailable"),
                        _ => (Sign::Task, "Open task"),
                    };
                    words = words.child(
                        Button::icon(("linked-task", row), sign, name)
                            .size(ButtonSize::Small)
                            .kind(ButtonKind::Bare)
                            .on_press(act(cx, move |s, w, cx| {
                                cx.stop_propagation();
                                s.open_pin(id, w, cx)
                            })),
                    );
                } else {
                    let title = body.to_owned();
                    let handle = w
                        .use_keyed_state(("check-actions", row), cx, |_, cx| cx.focus_handle())
                        .read(cx)
                        .clone();
                    let focused = handle.contains_focused(w, cx);
                    words = words.track_focus(&handle).child(
                        div()
                            .opacity(if focused && w.last_input_was_keyboard() {
                                1.
                            } else {
                                0.
                            })
                            .group_hover("check-line", |e| e.opacity(1.))
                            .child(
                                Button::icon(("make-task", row), Sign::Task, "Make a task")
                                    .size(ButtonSize::Small)
                                    .kind(ButtonKind::Bare)
                                    .on_press(act(cx, move |s, _, cx| {
                                        cx.stop_propagation();
                                        s.make_check_task(row, title.clone(), cx)
                                    })),
                            ),
                    );
                }
            }
            line = line.child(words)
        }
        line.cursor_text()
            .on_click(cx.listener(move |s, _, w, cx| s.paragraph(row, usize::MAX, w, cx)))
            .into_any_element()
    }
}
