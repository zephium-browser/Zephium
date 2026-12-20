use super::super::{act, words::say_day};
use super::*;
use gpui::StyledImage;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Pixels, StatefulInteractiveElement, Styled,
};
use zephium_ui::{
    parts::{inline, Button, ButtonKind, ButtonSize, Check, Checked, Typed as _},
    sign::Sign,
    tokens::{radius, size, space, text, ActiveLook as _},
};

fn button(key: &'static str, label: &'static str) -> Button {
    Button::new(key, label)
        .size(ButtonSize::Small)
        .kind(ButtonKind::Bare)
}
fn icon(key: &'static str, sign: Sign, label: &'static str) -> Button {
    Button::icon(key, sign, label)
        .size(ButtonSize::Small)
        .kind(ButtonKind::Bare)
}

impl Shell {
    pub(in crate::shell::places) fn render_books(
        &mut self,
        width: Pixels,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        if !self.places.books.loaded {
            self.list_notes(false, w, cx);
        }
        let folder = self.places.books.folder;
        let query = self.line(
            if folder {
                "Folder name"
            } else {
                "Search notes"
            },
            Self::note_enter,
            w,
            cx,
        );
        if !folder && self.places.books.search != query.read(cx).value().as_ref() {
            self.places.books.search = query.read(cx).value().to_string();
            self.list_notes(false, w, cx);
        }
        let b = &self.places.books;
        let narrow = width < size::menu_wide() * 3. + space::s32();
        let margin = if narrow { space::s16() } else { space::s32() };
        let mut main = div()
            .flex()
            .flex_col()
            .min_w_0()
            .flex_1()
            .h_full()
            .gap(space::s16());
        let mut header = div()
            .flex()
            .items_center()
            .gap(space::s6())
            .when(narrow, |el| {
                el.child(button("library", "Notes").sign(Sign::Down).on_press(act(
                    cx,
                    |s, _, cx| {
                        s.places.books.menu = !s.places.books.menu;
                        cx.notify()
                    },
                )))
            })
            .child(
                div()
                    .flex_1()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .one_line()
                    .child(
                        b.doc
                            .as_ref()
                            .map(|d| {
                                d.summary
                                    .path
                                    .rsplit_once('/')
                                    .map_or(String::new(), |(dir, _)| dir.into())
                            })
                            .unwrap_or_default(),
                    ),
            );
        if let Some(d) = &b.doc {
            let id = d.summary.id.clone();
            let pinned = d.summary.pinned;
            let resource = ResourceId::parse(&id);
            header = header
                .child(
                    icon("pin", Sign::Pin, if pinned { "Unpin" } else { "Pin" })
                        .on(pinned)
                        .on_press(act(cx, move |s, w, cx| {
                            s.book_action(
                                Book::Call(Call::SetPinned {
                                    id: id.clone(),
                                    pinned: !pinned,
                                }),
                                w,
                                cx,
                            )
                        })),
                )
                .child(icon("folder", Sign::Folder, "Move to folder").on_press(act(
                    cx,
                    |s, _, cx| {
                        s.places.books.folder = !s.places.books.folder;
                        s.places.line = None;
                        cx.notify()
                    },
                )))
                .child(
                    button("put", "On canvas").on_press(act(cx, move |s, w, cx| {
                        if let Some(id) = resource {
                            s.book_action(Book::Place(id), w, cx)
                        }
                    })),
                );
        }
        header = header.child(
            icon(
                "beside-notes",
                if self.places.beside {
                    Sign::Open
                } else {
                    Sign::Split
                },
                "Toggle split view",
            )
            .on_press(act(cx, |s, _, cx| s.split_panel(cx))),
        );
        main = main.child(header);
        if folder {
            main = main.child(
                div()
                    .flex()
                    .child(div().flex_1().child(inline::line(
                        &query,
                        "Folder name",
                        FontWeight::NORMAL,
                    )))
                    .child(
                        button("move-note", "Move")
                            .on_press(act(cx, |s, w, cx| s.note_enter(false, w, cx))),
                    ),
            )
        }
        if let Some(message) = b.error {
            main = main.child(
                div().step(text::small()).child(message).child(
                    button(
                        "retry-notes",
                        if message.starts_with("This note") {
                            "Save a copy"
                        } else {
                            "Try again"
                        },
                    )
                    .on_press(act(cx, |s, w, cx| {
                        if s.places.books.doc.as_ref().is_some_and(|d| d.dirty) {
                            s.save_note(cx)
                        } else {
                            s.places.books.error = None;
                            s.list_notes(false, w, cx)
                        }
                    })),
                ),
            )
        }
        if let Some(d) = &b.doc {
            let list = gpui::list(
                d.list.clone(),
                cx.processor(|s, i, w, cx| s.book_row(i, w, cx)),
            )
            .size_full();
            main = main.child(div().flex_1().min_h_0().child(list));
        } else if b.error.is_none() {
            main = main.child(div().step(text::body()).child("Opening notes…"))
        }
        let mut panel = div()
            .flex()
            .justify_center()
            .size_full()
            .px(margin)
            .text_color(look.ink.primary);
        let mut content = div()
            .flex()
            .h_full()
            .w_full()
            .max_w(size::menu_wide() * 5.)
            .gap(space::s32());
        if !narrow || b.menu {
            let mut rail = div()
                .flex()
                .flex_col()
                .gap(space::s12())
                .h_full()
                .w(if narrow {
                    width - margin * 2.
                } else {
                    size::menu_wide()
                })
                .flex_none()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(div().flex_1().step(text::title()).child("Notes"))
                        .child(
                            icon("new-note", Sign::Add, "New note")
                                .on_press(act(cx, |s, w, cx| {
                                    s.read_note(command(String::new()), w, cx)
                                })),
                        )
                        .when(narrow, |el| {
                            el.child(icon("back", Sign::Close, "Close").on_press(act(
                                cx,
                                |s, _, cx| {
                                    s.places.books.menu = false;
                                    cx.notify()
                                },
                            )))
                        }),
                );
            if !folder {
                rail = rail.child(inline::line(&query, "Search notes", FontWeight::NORMAL));
            }
            let mut rows = div()
                .id("note-index")
                .overflow_y_scroll()
                .min_h_0()
                .flex_1();
            for (i, n) in b.items.iter().enumerate() {
                let id = n.id.clone();
                let date = n
                    .modified_at
                    .parse()
                    .ok()
                    .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
                    .and_then(|t| {
                        t.to_zoned(jiff::tz::TimeZone::system())
                            .date()
                            .to_string()
                            .parse()
                            .ok()
                    })
                    .map(|date| say_day(date, self.today()))
                    .unwrap_or_default();
                let selected = b.doc.as_ref().is_some_and(|d| d.summary.id == id);
                rows = rows.child(
                    div()
                        .id(("note-index", i))
                        .p(space::s8())
                        .rounded(radius::row())
                        .cursor_pointer()
                        .when(selected, |el| el.bg(look.fill.quiet_on))
                        .hover(|el| el.bg(look.fill.quiet_hover))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(space::s6())
                                .when(n.pinned, |el| {
                                    el.child(
                                        zephium_ui::sign::Glyph::new(Sign::Pin)
                                            .size(size::icon_s())
                                            .color(look.ink.secondary),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .one_line()
                                        .step(text::label())
                                        .child(n.title.clone()),
                                )
                                .child(
                                    div()
                                        .step(text::small())
                                        .text_color(look.ink.tertiary)
                                        .child(date),
                                ),
                        )
                        .child(
                            div()
                                .one_line()
                                .step(text::body())
                                .text_color(look.ink.secondary)
                                .child(n.preview.clone()),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.read_note(Call::Get { id: id.clone() }, w, cx)
                        })),
                );
            }
            if b.next.is_some() {
                rows = rows.child(
                    button("more-notes", "Next")
                        .on_press(act(cx, |s, w, cx| s.list_notes(true, w, cx))),
                )
            }
            if b.items.is_empty() && !b.search.is_empty() {
                rows = rows.child("No matches")
            }
            content = content.child(rail.child(rows));
        }
        if !(narrow && b.menu) {
            content = content.child(main)
        }
        panel = panel.child(content);
        panel.into_any_element()
    }
    fn book_row(&mut self, row: usize, _w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let Some(d) = &self.places.books.doc else {
            return div().into_any_element();
        };
        if row >= d.body.lines_len() {
            return div().into_any_element();
        }
        let source = d.body.slice_line(row).to_string();
        if let Some((_, data)) = source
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
        let step = if source.starts_with("# ") {
            text::heading()
        } else if source.starts_with("## ") {
            text::title()
        } else {
            text::reading()
        };
        let mut line = div()
            .id(("paragraph", row))
            .w_full()
            .min_h(step.line)
            .py(space::s4())
            .step(step);
        if d.row == row
            && let Some((field, _)) = &d.input
        {
            let target = field.clone();
            let input = field.read(cx);
            let range = input.selected_range();
            if !range.is_empty() {
                let mut tools = div().flex().gap(space::s4());
                for (id, name, left, right) in [
                    ("strong", "Bold", "**", "**"),
                    ("em", "Italic", "*", "*"),
                    ("code", "Code", "`", "`"),
                    ("link", "Link", "[", "](https://)"),
                ] {
                    let selected = range.clone();
                    let f = field.clone();
                    tools = tools.child(button(id, name).on_press(act(cx, move |_, w, cx| {
                        f.update(cx, |v, cx| {
                            let raw = v.value();
                            if let Some(value) = raw.get(selected.clone()) {
                                v.set_selected_range(selected.clone(), cx);
                                v.replace(format!("{left}{value}{right}"), w, cx);
                                v.focus(w, cx)
                            }
                        })
                    })));
                }
                line = line.child(tools);
            }
            line = line
                .capture_key_down(cx.listener(Self::paragraph_key))
                .child(inline::paragraph(field, step, move |text, w, cx| {
                    if text.len() <= MAX_NOTE_BYTES {
                        target.update(cx, |input, cx| input.replace(clean(&text), w, cx))
                    }
                }));
            let typed = input.value();
            if let Some(prefix) = typed.get(..input.cursor())
                && (prefix == "/" || prefix.ends_with('@'))
            {
                let mut choices = div()
                    .id("pieces")
                    .max_h(size::menu_wide())
                    .overflow_y_scroll();
                for (i, (name, mark)) in self.pieces(prefix.ends_with('@')).into_iter().enumerate()
                {
                    choices = choices.child(
                        div()
                            .id(("piece", i))
                            .cursor_pointer()
                            .step(text::body())
                            .p(space::s6())
                            .hover(|el| el.bg(look.fill.quiet))
                            .child(name)
                            .on_click(cx.listener(move |s, _, w, cx| s.insert_piece(&mark, w, cx))),
                    );
                }
                line = line.child(choices)
            }
            return line.into_any_element();
        }
        let check = source.starts_with("- [ ] ") || source.starts_with("- [x] ");
        let quote = source.starts_with("> ");
        let body = if check {
            &source[6..]
        } else {
            source
                .strip_prefix("> ")
                .or_else(|| source.strip_prefix("- "))
                .unwrap_or(&source)
        };
        if source == "---" {
            line = line.child(
                div()
                    .mt(space::s8())
                    .border_t_1()
                    .border_color(look.ink.faint),
            )
        } else {
            let mut plain = String::new();
            let mut spans = vec![];
            let mut links = vec![];
            let mut ranges = vec![];
            let mut task = None;
            for run in zephium_host::product::paragraph(body) {
                let start = plain.len();
                plain.push_str(&run.text);
                let range = start..plain.len();
                let mut style = gpui::HighlightStyle {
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
            let weak = cx.weak_entity();
            let text = gpui::InteractiveText::new(
                ("words", row),
                gpui::StyledText::new(plain).with_highlights(spans),
            )
            .on_click(ranges, move |i, w, cx| {
                if let Some(url) = links.get(i) {
                    let _ = weak.update(cx, |s, cx| s.reference(url, w, cx));
                    cx.stop_propagation()
                }
            });
            let mut words = div().flex().gap(space::s8()).when(quote, |el| {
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
                words = words.child(
                    Check::new(
                        ("check", row),
                        body.to_owned(),
                        if done { Checked::Yes } else { Checked::No },
                    )
                    .bare()
                    .in_list()
                    .on_change(move |_, w, cx| toggle(w, cx)),
                );
            } else if source.starts_with("- ") {
                words = words.child("•")
            }
            words = words.child(div().flex_1().min_w_0().child(text));
            if check && task.is_none() {
                let title = body.to_owned();
                words = words.child(
                    Button::icon(("make-task", row), Sign::Task, "Make a task")
                        .size(ButtonSize::Small)
                        .kind(ButtonKind::Bare)
                        .on_press(act(cx, move |s, _, cx| {
                            s.make_check_task(row, title.clone(), cx)
                        })),
                );
            }
            line = line.child(words)
        }
        line.cursor_text()
            .on_click(cx.listener(move |s, _, w, cx| s.paragraph(row, usize::MAX, w, cx)))
            .into_any_element()
    }
}
