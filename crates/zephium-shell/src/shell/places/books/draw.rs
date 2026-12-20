use super::super::{act, words::note_date};
use super::*;
use gpui::StyledImage;
use gpui::{
    div, prelude::FluentBuilder as _, Animation, AnimationExt as _, AnyElement, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Pixels, StatefulInteractiveElement, Styled,
};
use zephium_ui::{
    parts::{
        inline, Body, Button, ButtonKind, ButtonSize, Check, Checked, Menu, MenuItem, Opens,
        SearchField, Typed as _,
    },
    sign::Sign,
    tokens::{motion, radius, size, space, text, ActiveLook as _},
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
        let keyboard = self
            .places
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let b = &self.places.books;
        let narrow = width < size::menu_wide() * 3. + space::s32();
        let margin = if narrow { space::s16() } else { space::s32() };
        let mut main = div()
            .relative()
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
            let resource = ResourceId::parse(&d.summary.id);
            let menu =
                Menu::new("note-actions", size::menu_wide().min(width - margin * 2.)).group(vec![
                    MenuItem::new("put", "On canvas")
                        .sign(Sign::Canvas)
                        .on_press(act(cx, move |s, w, cx| {
                            if let Some(id) = resource {
                                s.book_action(Book::Place(id), w, cx)
                            }
                        })),
                    MenuItem::new("folder", "Move to folder")
                        .sign(Sign::Folder)
                        .on_press(act(cx, |s, w, cx| {
                            s.places.books.folder = true;
                            s.places.line = None;
                            s.line("Folder name", Self::note_enter, w, cx);
                            s.focus_line(w, cx);
                            cx.notify()
                        })),
                ]);
            let pinned = d.summary.pinned;

            header = header
                .child(
                    icon("pin", Sign::Pushpin, if pinned { "Unpin" } else { "Pin" })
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
                .child(
                    Opens::new(
                        "note-menu",
                        |open, press| {
                            icon("more-note", Sign::More, "Note actions")
                                .on(open)
                                .on_press(move |w, cx| press(w, cx))
                        },
                        Body::Menu(menu),
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .asked(b.actions),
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
                cx.processor(|s, i, w, cx| {
                    div()
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(s.book_row(i, w, cx))
                        .into_any_element()
                }),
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
                rail = rail.child(SearchField::field(
                    &query,
                    "Search notes",
                    if cfg!(target_os = "macos") {
                        "⌘F"
                    } else {
                        "Ctrl F"
                    },
                    if narrow {
                        width - margin * 2.
                    } else {
                        size::menu_wide()
                    },
                ));
            }
            let mut rows = div()
                .id("note-index")
                .overflow_y_scroll()
                .min_h_0()
                .flex_1();
            let first = super::super::week_start();
            let today = self.today();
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
                    .map(|date| note_date(date, today, first))
                    .unwrap_or_default();
                let selected = b.doc.as_ref().is_some_and(|d| d.summary.id == id);
                rows = rows.child(
                    div()
                        .id(("note-index", i))
                        .role(gpui::Role::Button)
                        .aria_label(n.title.clone())
                        .aria_selected(selected)
                        .tab_index(0)
                        .focus_visible(|e| e.bg(look.fill.quiet_on))
                        .on_key_down(cx.listener({
                            let id = id.clone();
                            move |s, e: &gpui::KeyDownEvent, w, cx| {
                                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                                    s.read_note(Call::Get { id: id.clone() }, w, cx);
                                    w.prevent_default();
                                    cx.stop_propagation();
                                }
                            }
                        }))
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
                                        zephium_ui::sign::Glyph::new(Sign::Pushpin)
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
        panel
            .id("notes")
            .track_focus(&keyboard)
            .on_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, w, cx| {
                if keyboard.is_focused(w)
                    && e.keystroke.key == "enter"
                    && let Some(doc) = &s.places.books.doc
                {
                    s.paragraph(doc.row, usize::MAX, w, cx);
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, w, cx| {
                let k = &e.keystroke;
                let b = &mut s.places.books;
                match k.key.as_str() {
                    "f" if k.modifiers.secondary(cx) => {
                        b.menu = narrow;
                        if b.folder {
                            b.folder = false;
                            s.places.line = None;
                        }
                        s.line("Search notes", Self::note_enter, w, cx);
                        s.focus_line(w, cx)
                    }
                    "escape" if b.folder || b.menu => {
                        if b.folder {
                            b.folder = false;
                            s.places.line = None
                        } else {
                            b.menu = false
                        }
                        s.focus_place(w, cx)
                    }
                    "f10" if k.modifiers.shift && b.doc.is_some() => {
                        b.actions = b.actions.wrapping_add(1);
                    }
                    _ => return,
                }
                w.prevent_default();
                cx.stop_propagation();
                cx.notify()
            }))
            .into_any_element()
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
    fn book_row(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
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
        let step = super::super::super::note::note_step(&source);
        let active = d.row == row && d.input.is_some();
        let short = !active && (source.is_empty() || source == "---");
        let mut line = div()
            .id(("paragraph", row))
            .w_full()
            .when(
                !source.starts_with('|') && !source.starts_with("!["),
                |el| el.max_w(text::reading().size * 34.),
            )
            .when(!short, |el| el.min_h(step.line).py(space::s2()).step(step))
            .when(short, |el| el.h(space::s8()))
            .when(source.starts_with("## "), |el| {
                el.pt(space::s8()).pb(space::s4())
            })
            .when(source.starts_with("# "), |el| el.pb(space::s8()));
        if d.row == row
            && let Some((field, _)) = &d.input
        {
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
                    let tools = tools
                        .occlude()
                        .rounded(radius::row())
                        .bg(look.fill.paper)
                        .p(space::s4());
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
                    .mt(space::s4())
                    .border_t_1()
                    .border_color(look.ink.faint),
            )
        } else if !source.is_empty() {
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
            let styled = gpui::StyledText::new(plain).with_highlights(spans);
            if links.is_empty() && !check && !quote && !source.starts_with("- ") {
                return line
                    .child(styled)
                    .cursor_text()
                    .on_click(cx.listener(move |s, _, w, cx| s.paragraph(row, usize::MAX, w, cx)))
                    .into_any_element();
            }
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
            } else if source.starts_with("- ") {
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
