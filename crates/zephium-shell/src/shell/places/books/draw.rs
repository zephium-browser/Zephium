use super::super::act;
use super::write::Go;
use super::*;
use gpui::StyledImage;
use gpui::{
    div, prelude::FluentBuilder as _, Animation, AnimationExt as _, AnyElement, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Pixels, StatefulInteractiveElement, Styled,
};
use words::{Face, Kind};
use zephium_ui::{
    parts::{inline, place, Button, ButtonKind, ButtonSize, Check, Checked, Typed as _},
    sign::Sign,
    tokens::{motion, radius, size, space, text, ActiveLook as _, Depth},
};

/// Where words stand, and in what size.
#[derive(Clone, Copy)]
struct Place {
    row: usize,
    cell: usize,
    step: zephium_ui::tokens::Step,
    active: bool,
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
            let query = self.line(
                At::Notes,
                "Find a note, or start one",
                Self::note_enter,
                w,
                cx,
            );
            if self.places.books.search != query.read(cx).value().as_ref() {
                self.places.books.search = query.read(cx).value().to_string();
                self.list_notes(false, w, cx);
            }
        }
        // Whole, the note is in the middle, and the card can hold the list.
        let whole = self.places.open == Some(Panel::Notes);
        let apart = self.lists_in_card(Panel::Notes);
        let folded = side || place::narrow(width);
        if !side {
            self.first_note(w, cx);
        }
        let only_list = side && whole;
        let list = only_list || !apart && (!folded || self.places.books.lists());
        let mut folder = self.folder_line(w, cx).filter(|_| list || !apart);
        // The list has the keyboard where both are to be seen apart.
        let at = if apart && !side {
            At::Middle
        } else {
            At::Notes
        };
        let keyboard = self.places.hands.at_mut(at).focus(cx);
        let lists = list;
        let list = list.then(|| self.note_list(side, w, cx));
        // Where the list is not on screen, the name is asked over the note.
        let over = folder.take_if(|_| list.is_none());
        let note = (!only_list && (!folded || list.is_none())).then(|| {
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
                .child(self.note_head(side, folded && !apart, cx))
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
                    .when(!folded, |el| el.w(size::card()))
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
                if keyboard.is_focused(w) && s.note_key(e, lists, folded && !only_list, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, w, cx| {
                let k = &e.keystroke;
                let link = s.places.books.doc.as_mut().and_then(|d| d.linking.take());
                match k.key.as_str() {
                    "escape" if link.is_some() => {
                        if let Some((_, range, _)) = link {
                            s.end_link(range, w, cx)
                        }
                    }
                    "f" if k.modifiers.secondary(cx) => {
                        let b = &mut s.places.books;
                        b.menu = true;
                        b.end_folder(&mut s.places.hands.notes.line);
                        s.line(
                            At::Notes,
                            "Find a note, or start one",
                            Self::note_enter,
                            w,
                            cx,
                        );
                        s.focus_line(At::Notes, w, cx)
                    }
                    "escape" if s.places.books.folder.is_some() => {
                        s.places.books.end_folder(&mut s.places.hands.notes.line);
                        s.focus_at(At::Notes, w, cx)
                    }
                    "escape" if folded && !apart && !lists => s.show_notes(w, cx),
                    "escape" if s.places.books.trash || s.places.books.mentions.is_some() => {
                        s.show_notes(w, cx)
                    }
                    "f10" if k.modifiers.shift => {
                        if let Some(id) = s.places.books.current_note() {
                            let at = w.mouse_position();
                            s.open_menu(crate::shell::menu::Subject::Note(id), at, w, cx);
                        }
                    }
                    _ => {
                        if let Some(d) = &mut s.places.books.doc {
                            d.linking = link
                        }
                        return;
                    }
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
        let table = words::cells(&d.line(row)).is_some() && !d.in_code(row);
        if (self.stands_alone(row) || table)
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
        list: bool,
        folded: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        if k.modifiers.modified() {
            return false;
        }
        match k.key.as_str() {
            "up" if list => self.note_move(-1, cx),
            "down" if list => self.note_move(1, cx),
            "n" => self.start_note("", w, cx),
            "/" if list => self.focus_line(At::Notes, w, cx),
            "enter" => {
                let cursor = self.places.hands.notes.cursor.filter(|_| list);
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

    pub(super) fn page_name(&self, url: &str) -> Option<gpui::SharedString> {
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
        let fence = d.fence(row);
        let code = d.in_code(row) || fence;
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
        let active = d.row == row && d.input.is_some();
        if fence {
            // The room at both ends of a piece of code.
            let first = !d.in_code(row);
            return div()
                .id(("fence", row))
                .w_full()
                .max_w(Self::note_width())
                .h(space::s8())
                .bg(look.fill.quiet)
                .when(first, |el| el.mt(space::s8()).rounded_t(radius::row()))
                .when(!first, |el| el.mb(space::s8()).rounded_b(radius::row()))
                .cursor_text()
                .on_click(cx.listener(move |s, _, w, cx| s.paragraph(row, 0, w, cx)))
                .into_any_element();
        }
        if !code && source.trim_end() == "---" {
            return div()
                .id(("rule", row))
                .w_full()
                .max_w(Self::note_width())
                .py(space::s12())
                .cursor_text()
                .child(div().border_t_1().border_color(look.ink.faint))
                .on_click(cx.listener(move |s, _, w, cx| s.paragraph(row, 0, w, cx)))
                .into_any_element();
        }
        if !code && let Some(cells) = words::cells(&source) {
            return self.table_row(row, &source, &cells, cx);
        }
        if code {
            let step = text::reading();
            let line = self
                .words_row(row, 0, cx)
                .w_full()
                .max_w(Self::note_width())
                .min_h(step.line)
                .step(step)
                .bg(look.fill.quiet)
                .px(space::s12())
                .font_family(zephium_ui::look::text::mono());
            let words = words::Words::plain(source);
            let place = Place {
                row,
                cell: 0,
                step,
                active,
            };
            return line
                .child(self.words_of(place, &words, cx))
                .into_any_element();
        }
        let step = super::super::super::note::note_step(&source);
        let mark = words::lead(&source);
        // A list or a quote stands a little away from what it is not part of.
        let above = row
            .checked_sub(1)
            .filter(|&r| !d.fence(r))
            .map(|r| d.line(r));
        let above = above.filter(|above| !above.is_empty() && !source.is_empty());
        let apart = above.is_some_and(|above| {
            let of = |kind| match kind {
                Kind::Head(_) => None,
                kind => Some(std::mem::discriminant(&kind)),
            };
            let (above, here) = (of(words::lead(&above).kind), of(mark.kind));
            above.is_some() && here.is_some() && above != here
        });
        let words = match d.prose.get(&row) {
            Some(saved) => saved.words.clone(),
            None => {
                let words = std::rc::Rc::new(self.read_words(&source[mark.mark.len()..]));
                // A page's name can change, so only words are kept.
                let plain = words.runs().all(|(_, form)| form.link.is_none());
                if plain
                    && source.len() <= 2048
                    && let Some(d) = &mut self.places.books.doc
                {
                    if d.prose.len() >= 64 {
                        d.prose.retain(|i, _| i.abs_diff(row) < 32);
                    }
                    let saved = Prose {
                        source: source.clone(),
                        words: words.clone(),
                    };
                    d.prose.insert(row, saved);
                }
                words
            }
        };
        let short = !active && source.is_empty();
        let mut line = self
            .words_row(row, 0, cx)
            .w_full()
            .max_w(Self::note_width())
            .when(!short, |el| el.min_h(step.line).py(space::s2()).step(step))
            .when(short, |el| el.h(space::s8()))
            .when(apart, |el| el.pt(space::s8()))
            .when(mark.kind == Kind::Head(2), |el| {
                el.pt(space::s8()).pb(space::s4())
            })
            .when(mark.kind == Kind::Head(1), |el| el.pb(space::s8()));
        for (_, form) in words.runs().filter(|(_, form)| form.picture) {
            let to = form.link.as_ref().and_then(|l| l.to.strip_prefix("image:"));
            if let Some(id) = to.and_then(p::CardId::parse)
                && let Some(image) = self.board.borrow().media.picture(id)
            {
                line = line.child(
                    gpui::img(image)
                        .w_full()
                        .h(size::menu_wide())
                        .object_fit(gpui::ObjectFit::Contain),
                );
            }
        }
        let place = Place {
            row,
            cell: 0,
            step,
            active,
        };
        let text = self.words_of(place, &words, cx);
        let text = div().flex_1().min_w_0().child(text);
        let row_of = || {
            div()
                .group("check-line")
                .flex()
                .gap(space::s8())
                .pl(size::icon_l() * mark.deep as f32)
        };
        // Everything that stands before the words has the same room, so that
        // they stand under each other.
        let before = |el: gpui::Div| {
            el.flex_none()
                .w(size::icon_m())
                .h(step.line)
                .flex()
                .items_center()
        };
        let line = match mark.kind {
            Kind::Text | Kind::Head(_) => {
                // A page by its name has its picture before it.
                let lead = words.runs().next().and_then(|(run, form)| {
                    let link = form.link.as_ref().filter(|l| l.shown.is_some())?;
                    Some(self.site_lead(&link.to, &words.text()[run]))
                });
                match lead {
                    Some(lead) => line.child(
                        row_of()
                            .child(before(div()).child(lead.draw(look.ink.secondary, &look)))
                            .child(text),
                    ),
                    None => line.child(text),
                }
            }
            Kind::Quote => line.child(
                div()
                    .border_l_2()
                    .pl(space::s12())
                    .border_color(look.ink.faint)
                    .text_color(look.ink.secondary)
                    .child(text),
            ),
            Kind::Bullet => line.child(
                row_of()
                    .child(
                        before(div())
                            .justify_center()
                            .child(div().size(space::s4()).rounded_full().bg(look.ink.tertiary)),
                    )
                    .child(text),
            ),
            Kind::Number(n) => line.child(
                row_of()
                    .child(
                        before(div())
                            .w_auto()
                            .min_w(size::icon_m())
                            .figures()
                            .text_color(look.ink.secondary)
                            .child(format!("{n}.")),
                    )
                    .child(text),
            ),
            Kind::Check(ticked) => {
                let task = words.runs().find_map(|(_, form)| {
                    let to = form.link.as_ref()?.to.strip_prefix("task:")?;
                    ResourceId::parse(to)
                });
                let done = task
                    .and_then(|id| self.places_task(id))
                    .map_or(ticked, |t| t.state == super::super::TaskState::Done);
                line.child(
                    row_of()
                        .child(before(div()).child(self.tick(row, task, done, words.text(), cx)))
                        .child(text.when(done, |el| el.text_color(look.ink.tertiary)))
                        .child(self.line_task(row, task, words.text(), w, cx)),
                )
            }
        };
        line.into_any_element()
    }

    /// The box of a line to tick.
    fn tick(
        &self,
        row: usize,
        task: Option<ResourceId>,
        done: bool,
        name: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let toggle = act(cx, move |s, _, cx| {
            cx.stop_propagation();
            match task {
                Some(id) => {
                    if let Some(d) = &mut s.places.books.doc {
                        d.checked = (!done).then_some(row);
                    }
                    s.tick_task(id, done, cx)
                }
                None => s.tick_line(row, !done, cx),
            }
        });
        let mark = Check::new(
            ("check", row),
            name.to_owned(),
            if done { Checked::Yes } else { Checked::No },
        )
        .bare()
        .in_list()
        .on_change(move |_, w, cx| toggle(w, cx));
        let just = self.places.books.doc.as_ref().and_then(|d| d.checked);
        let side = size::control_s() - space::s8();
        if done && just == Some(row) && !self.reduce() {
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
        }
    }

    /// The task behind a line, or the way to make it one.
    fn line_task(
        &self,
        row: usize,
        task: Option<ResourceId>,
        title: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(id) = task {
            use super::super::TaskState;
            let (sign, name) = match self.places_task(id).map(|t| t.state) {
                Some(TaskState::Stopped) => (Sign::Close, "Open stopped task"),
                Some(TaskState::Running) => (Sign::Play, "Open running task"),
                Some(TaskState::Waiting) => (Sign::Clock, "Open waiting task"),
                Some(TaskState::Failed) => (Sign::NeedsYou, "Open failed task"),
                Some(TaskState::Paused) => (Sign::Pause, "Open paused task"),
                Some(TaskState::Done) => (Sign::Done, "Open completed task"),
                None => (Sign::Info, "Task unavailable"),
                _ => (Sign::Task, "Open task"),
            };
            return Button::icon(("linked-task", row), sign, name)
                .size(ButtonSize::Small)
                .kind(ButtonKind::Bare)
                .on_press(act(cx, move |s, w, cx| {
                    cx.stop_propagation();
                    s.open_pin(id, w, cx)
                }))
                .into_any_element();
        }
        if title.trim().is_empty() {
            return div().into_any_element();
        }
        let title = title.to_owned();
        let handle = w
            .use_keyed_state(("check-actions", row), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = handle.contains_focused(w, cx) && w.last_input_was_keyboard();
        div()
            .track_focus(&handle)
            .opacity(if focused { 1. } else { 0. })
            .group_hover("check-line", |e| e.opacity(1.))
            .child(
                Button::icon(("make-task", row), Sign::Task, "Make a task")
                    .size(ButtonSize::Small)
                    .kind(ButtonKind::Bare)
                    .on_press(act(cx, move |s, _, cx| {
                        cx.stop_propagation();
                        s.make_check_task(row, title.clone(), cx)
                    })),
            )
            .into_any_element()
    }

    /// A line that takes the pointer for its words.
    fn words_row(&self, row: usize, cell: usize, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let up = |s: &mut Self, cx: &mut Context<Self>| {
            let doc = s.places.books.doc.as_mut();
            if doc.is_some_and(|d| d.press.take().is_some()) {
                cx.notify()
            }
        };
        div()
            .id(("paragraph", row * 64 + cell.min(63)))
            .cursor_text()
            .on_mouse_move(cx.listener(move |s, e, w, cx| s.drag_words(row, e, w, cx)))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(move |s, _, _, cx| up(s, cx)),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(move |s, _, _, cx| up(s, cx)),
            )
    }

    fn table_row(
        &mut self,
        row: usize,
        source: &str,
        cells: &[std::ops::Range<usize>],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        if words::rule(source) {
            return div().into_any_element();
        }
        let Some(d) = &self.places.books.doc else {
            return div().into_any_element();
        };
        let table = |row: usize| {
            row < d.body.lines_len() && d.body.slice_line(row).chars().next() == Some('|')
        };
        let first = row == 0 || !table(row - 1);
        let last = !table(row + 1);
        let head = first && table(row + 1) && words::rule(&d.line(row + 1));
        let writing = d
            .input
            .as_ref()
            .filter(|_| d.row == row)
            .and(d.writing.cell);
        let mut step = text::body();
        if head {
            step.weight = text::label().weight;
        }
        let mut line = div()
            .w_full()
            .max_w(Self::note_width())
            .flex()
            .border_b_1()
            .border_color(look.ink.faint)
            .when(first, |el| el.mt(space::s8()))
            .when(last, |el| el.mb(space::s8()).border_b_0());
        for (i, cell) in cells.iter().enumerate() {
            let words = self.read_words(&source[cell.clone()]);
            let place = Place {
                row,
                cell: i,
                step,
                active: writing == Some(i),
            };
            line = line.child(
                self.words_row(row, i, cx)
                    .flex_1()
                    .min_w_0()
                    .min_h(step.line)
                    .py(space::s6())
                    .pr(space::s12())
                    .step(step)
                    .when(head, |el| el.text_color(look.ink.secondary))
                    .child(self.words_of(place, &words, cx)),
            );
        }
        line.into_any_element()
    }

    fn faces(
        &self,
        words: &words::Words,
        cx: &gpui::App,
    ) -> Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> {
        let look = cx.look();
        let line = zephium_ui::tokens::line::edge();
        words
            .runs()
            .filter(|(_, form)| **form != Default::default())
            .map(|(run, form)| {
                let style = gpui::HighlightStyle {
                    strikethrough: form.strike.then_some(gpui::StrikethroughStyle {
                        thickness: line,
                        color: None,
                    }),
                    underline: form.link.is_some().then_some(gpui::UnderlineStyle {
                        thickness: line,
                        color: Some(look.ink.tertiary),
                        ..Default::default()
                    }),
                    font_weight: form.bold.then_some(FontWeight::BOLD),
                    font_style: form.italic.then_some(gpui::FontStyle::Italic),
                    background_color: form.code.then_some(look.fill.quiet_on),
                    ..Default::default()
                };
                (run, style)
            })
            .collect()
    }

    /// The words of a line or a cell, to read or to write in.
    fn words_of(&self, place: Place, words: &words::Words, cx: &mut Context<Self>) -> AnyElement {
        let Place {
            row,
            cell,
            step,
            active,
        } = place;
        if active {
            return self.writing(row, step, cx);
        }
        let look = cx.look();
        let mut faces = self.faces(words, cx);
        let text = words.text();
        let mut whole = None;
        if let Some((from, to)) = self.chosen(cx)
            && (from.row..=to.row).contains(&row)
        {
            let start = if row == from.row { from.at } else { 0 };
            let end = if row == to.row { to.at } else { text.len() };
            let range = start.min(text.len())..end.min(text.len());
            if text.is_empty() {
                whole = Some(look.marked)
            } else if !range.is_empty() {
                let marked = gpui::HighlightStyle {
                    background_color: Some(look.marked),
                    ..Default::default()
                };
                faces = gpui::combine_highlights(faces, [(range, marked)]).collect();
            }
        }
        let shown =
            gpui::StyledText::new(gpui::SharedString::from(text.to_owned())).with_highlights(faces);
        let layout = shown.layout().clone();
        let known = self.places.books.doc.as_ref().map(|d| d.places.clone());
        let links: Vec<_> = words
            .runs()
            .filter_map(|(run, form)| Some((run, form.link.as_ref()?.to.clone())))
            .collect();
        let pressed = {
            let (layout, links) = (layout.clone(), links.clone());
            cx.listener(move |s, e: &gpui::MouseDownEvent, w, cx| {
                let on = |range: &std::ops::Range<usize>| {
                    let at = layout.index_for_position(e.position);
                    at.is_ok_and(|at| range.contains(&at))
                };
                // A press on a link follows it.
                if !e.modifiers.shift && links.iter().any(|(range, _)| on(range)) {
                    return;
                }
                cx.stop_propagation();
                s.press_words(row, cell, e, w, cx)
            })
        };
        let words = if links.is_empty() {
            shown.into_any_element()
        } else {
            let (ranges, to): (Vec<_>, Vec<_>) = links.into_iter().unzip();
            let weak = cx.weak_entity();
            gpui::InteractiveText::new(("words", row * 64 + cell.min(63)), shown)
                .on_click(ranges, move |i, w, cx| {
                    if let Some(url) = to.get(i) {
                        let _ = weak.update(cx, |s, cx| s.reference(url, w, cx));
                        cx.stop_propagation()
                    }
                })
                .into_any_element()
        };
        div()
            .relative()
            .min_h(if text.is_empty() && whole.is_none() && cell == 0 {
                space::s8()
            } else {
                step.line
            })
            .on_mouse_down(gpui::MouseButton::Left, pressed)
            .child(words)
            .children(whole.map(|tone| div().w(space::s4()).h(step.line).bg(tone)))
            // Known once it stands, for the caret to find its way.
            .when(cell == 0, |el| {
                el.child(
                    gpui::canvas(
                        move |_, _, _| {
                            if let Some(known) = known {
                                known.borrow_mut().insert(row, layout);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_0(),
                )
            })
            .into_any_element()
    }

    /// The field one writes in, with what it offers at the caret.
    fn writing(
        &self,
        row: usize,
        step: zephium_ui::tokens::Step,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let Some(d) = &self.places.books.doc else {
            return div().into_any_element();
        };
        let Some((field, _)) = &d.input else {
            return div().into_any_element();
        };
        inline::formed(field, self.faces(&d.writing.words, cx), cx);
        let mut line = div()
            .relative()
            .capture_any_mouse_down(
                cx.listener(move |s, e: &gpui::MouseDownEvent, w, cx| s.press_line(row, e, w, cx)),
            )
            .capture_key_down(cx.listener(|s, e, w, cx| {
                if s.paragraph_key(e, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation()
                }
            }));
        // Bound actions run before key capture, and the field would keep each
        // of these to its own line.
        macro_rules! goes {
            ($($action:ident => $go:ident),* $(,)?) => {$(
                line = line.capture_action(cx.listener(|s, _: &inline::$action, w, cx| {
                    if s.asking_link() {
                        return;
                    }
                    let key = match Go::$go {
                        Go::Up => "up",
                        Go::Down => "down",
                        Go::In => "tab",
                        _ => "",
                    };
                    if !key.is_empty() && s.slash_key(key, w, cx) || s.go(Go::$go, w, cx) {
                        cx.stop_propagation()
                    }
                }));
            )*};
        }
        goes! {
            MoveUp => Up, MoveDown => Down, MoveLeft => Left, MoveRight => Right,
            SelectUp => MoreUp, SelectDown => MoreDown, SelectLeft => MoreLeft,
            SelectRight => MoreRight, MoveToStart => Top, MoveToEnd => Bottom,
            SelectToStart => MoreTop, SelectToEnd => MoreBottom, SelectAll => All,
            MoveHome => Else, MoveEnd => Else, MoveToPreviousWord => Else,
            MoveToNextWord => Else, Backspace => Back, Delete => Forward,
            IndentInline => In, OutdentInline => Out,
        }
        line = line
            .capture_action(cx.listener(|s, _: &inline::Enter, w, cx| {
                if !s.asking_link() && s.slash_key("enter", w, cx) {
                    cx.stop_propagation()
                }
            }))
            .capture_action(cx.listener(|s, _: &inline::Undo, w, cx| {
                if !s.asking_link() {
                    cx.stop_propagation();
                    s.step_paragraph(true, w, cx)
                }
            }))
            .capture_action(cx.listener(|s, _: &inline::Redo, w, cx| {
                if !s.asking_link() {
                    cx.stop_propagation();
                    s.step_paragraph(false, w, cx)
                }
            }))
            .capture_action(cx.listener(|s, _: &inline::Copy, w, cx| {
                if !s.asking_link() && s.copy_marked(false, w, cx) {
                    cx.stop_propagation()
                }
            }))
            .capture_action(cx.listener(|s, _: &inline::Cut, w, cx| {
                if !s.asking_link() && s.copy_marked(true, w, cx) {
                    cx.stop_propagation()
                }
            }))
            .capture_action(cx.listener(|s, _: &inline::Paste, w, cx| {
                if !s.asking_link()
                    && let Some(item) = cx.read_from_clipboard()
                {
                    cx.stop_propagation();
                    s.paste_here(&item, w, cx)
                }
            }));
        let weak = cx.weak_entity();
        let target = field.clone();
        let editor = move |step| {
            let weak = weak.clone();
            inline::paragraph(&target, step, move |item, w, cx| {
                let _ = weak.update(cx, |s, cx| s.paste_here(item, w, cx));
            })
            .into_any_element()
        };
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
        let input = field.read(cx);
        let at = input.prepaint_caret_geometry().map(|g| {
            let caret = g.cursor_bounds();
            let top = caret.top() + g.scroll_offset().y;
            let below = top + g.line_height() + space::s4();
            (caret.left() - space::s8(), top - space::s4(), below)
        });
        let Some((left, top, below)) = at else {
            return line.into_any_element();
        };
        // It never lies on the words that are marked under it.
        let up = d.anchor.is_some_and(|anchor| anchor.row > row);
        let over = |el: AnyElement| {
            gpui::deferred(
                gpui::anchored()
                    .anchor(if up {
                        gpui::Anchor::BottomLeft
                    } else {
                        gpui::Anchor::TopLeft
                    })
                    .position(gpui::point(left, if up { top } else { below }))
                    .snap_to_window_with_margin(space::s8())
                    .child(el),
            )
            .with_priority(1)
        };
        let marked = !input.selected_range().is_empty() || d.anchor.is_some();
        if d.linking.is_some() || marked && d.press.is_none() {
            return line.child(over(self.word_bar(row, cx))).into_any_element();
        }
        let Some((mention, items)) = self.note_offers(cx) else {
            return line.into_any_element();
        };
        let choice = d.choice % items.len();
        let mut choices = div()
            .id("pieces")
            .track_scroll(&d.choices)
            .w(size::menu_wide())
            .max_h(size::menu_row() * 7.5)
            .overflow_y_scroll();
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
                    .when(i == choice, |el| el.bg(look.fill.quiet_on))
                    .cursor_pointer()
                    .step(text::body())
                    .text_color(look.ink.primary)
                    .hover(|el| el.bg(look.fill.quiet))
                    .when(!kind.is_empty(), |el| el.child(Self::piece_glyph(kind, cx)))
                    .child(div().min_w_0().one_line().child(name))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if mention {
                            s.insert_piece(&mark, w, cx)
                        } else {
                            s.apply_block(&mark, true, w, cx)
                        }
                    })),
            );
        }
        line.child(over(
            self.popped(Depth::Overlay, cx)
                .child(choices)
                .into_any_element(),
        ))
        .into_any_element()
    }

    fn asking_link(&self) -> bool {
        let doc = self.places.books.doc.as_ref();
        doc.is_some_and(|d| d.linking.is_some())
    }

    /// What can be done with the marked words.
    fn word_bar(&self, row: usize, cx: &Context<Self>) -> AnyElement {
        let Some(d) = &self.places.books.doc else {
            return div().into_any_element();
        };
        let icon = |key: &'static str, sign, name: &'static str, keys: &'static str| {
            Button::icon(key, sign, name)
                .size(ButtonSize::Small)
                .kind(ButtonKind::Bare)
                .help_keys(keys)
        };
        let keys = |mac, windows| if cfg!(windows) { windows } else { mac };
        let mut bar = div().flex().items_center().gap(space::s2());
        if let Some((field, range, _)) = &d.linking {
            let range = range.clone();
            let there = d.writing.words.link_at(range.start).is_some();
            bar = bar
                .child(
                    div()
                        .w(size::menu_wide())
                        .px(space::s8())
                        .child(inline::words(field, "Address", text::body())),
                )
                .when(there, |el| {
                    el.child(
                        icon("no-link", Sign::Close, "Take the link away", "")
                            .on_press(act(cx, move |s, w, cx| {
                                s.link_words(range.clone(), None, w, cx)
                            })),
                    )
                });
        } else {
            let kind = self.kind_marked(cx);
            let code = d.in_code(d.row) && d.anchor.is_none();
            let cell = d.writing.cell.is_some();
            let mut lines = vec![];
            if !code && !cell {
                for (key, sign, name, keys, mark, on) in [
                    (
                        "mark-heading",
                        Sign::Heading,
                        "Heading",
                        keys("⌥⌘2", "Ctrl Alt 2"),
                        "## ",
                        matches!(kind, Some(Kind::Head(_))),
                    ),
                    (
                        "mark-ticks",
                        Sign::Task,
                        "Tick list",
                        keys("⇧⌘L", "Ctrl Shift L"),
                        "- [ ] ",
                        matches!(kind, Some(Kind::Check(_))),
                    ),
                ] {
                    // Pressed again, any heading is plain words.
                    let mark = if on && mark == "## " { "" } else { mark };
                    lines.push(
                        icon(key, sign, name, keys)
                            .on(on)
                            .on_press(act(cx, move |s, w, cx| s.set_block(mark, w, cx))),
                    );
                }
            }
            let split = !lines.is_empty();
            bar = bar.children(lines).when(split, |el| {
                el.child(
                    div()
                        .mx(space::s4())
                        .h(size::icon_m())
                        .border_l_1()
                        .border_color(cx.look().ink.faint),
                )
            });
            if !code {
                for (key, sign, name, keys, face) in [
                    (
                        "strong",
                        Sign::Bold,
                        "Bold",
                        keys("⌘B", "Ctrl B"),
                        Face::Bold,
                    ),
                    (
                        "em",
                        Sign::Italic,
                        "Italic",
                        keys("⌘I", "Ctrl I"),
                        Face::Italic,
                    ),
                    (
                        "strike",
                        Sign::Strike,
                        "Struck through",
                        keys("⇧⌘X", "Ctrl Shift X"),
                        Face::Strike,
                    ),
                    ("code", Sign::Code, "Code", keys("⌘E", "Ctrl E"), Face::Code),
                ] {
                    let on = self.has_face(face, cx);
                    bar = bar.child(
                        icon(key, sign, name, keys)
                            .on(on)
                            .on_press(act(cx, move |s, w, cx| s.toggle_face(face, w, cx))),
                    );
                }
                if d.anchor.is_none() {
                    let on = d.writing.words.link_at(self.marked(cx).start).is_some();
                    bar = bar.child(
                        icon("link", Sign::Link, "Link", keys("⌘K", "Ctrl K"))
                            .on(on)
                            .on_press(act(cx, |s, w, cx| s.ask_link(w, cx))),
                    );
                }
            } else {
                return div().into_any_element();
            }
        }
        // The words keep the caret while one presses here.
        let writes = d.linking.is_some();
        let bar = self
            .popped(Depth::Control, cx)
            .when(!writes, |el| {
                el.capture_any_mouse_down(|_, w, _| w.prevent_default())
            })
            .child(bar);
        if self.reduce() {
            return bar.into_any_element();
        }
        bar.with_animation(
            ("selection", row),
            Animation::new(motion::menu_seen()),
            |el, t| el.opacity(t).mt(space::s4() * (1. - t)),
        )
        .into_any_element()
    }
}
