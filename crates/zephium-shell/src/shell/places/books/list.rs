//! The notes there are, the head of an open one, and what can be done with
//! them.
use super::super::{
    act, act_at,
    words::{clock, local_date, say_day},
};
use super::*;
use crate::shell::menu::Subject;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, StyledImage as _,
};
use zephium_core::tasks::Date;
use zephium_ui::{
    material::{Lit as _, Reach, Relief},
    parts::{
        place::{self, Compose, Empty, GroupHead},
        Button, ButtonKind, ButtonSize, Menu, MenuItem, Typed as _,
    },
    sign::{Glyph, Sign},
    tokens::{radius, size, space, text, ActiveLook as _, Depth},
};

fn icon(key: &'static str, sign: Sign, label: &'static str) -> Button {
    Button::icon(key, sign, label).kind(ButtonKind::Bare)
}

/// Why notes stand together, the first first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kin {
    Pinned,
    /// It lies in the open workspace.
    Here,
    Today,
    Week,
    Earlier,
}

impl Shell {
    fn note_time(note: &NoteSummary) -> Option<jiff::Zoned> {
        let at = note.modified_at.parse().ok()?;
        let at = jiff::Timestamp::from_millisecond(at).ok()?;
        Some(at.to_zoned(jiff::tz::TimeZone::system()))
    }

    fn note_day(note: &NoteSummary) -> Option<Date> {
        local_date(&Self::note_time(note)?)
    }

    fn kin(&self, note: &NoteSummary) -> Kin {
        let today = self.today();
        let id = ResourceId::parse(&note.id);
        let here =
            |c: &std::sync::Arc<p::Card>| matches!(c.kind, p::CardKind::Note(n) if Some(n) == id);
        let day = Self::note_day(note);
        if note.pinned {
            Kin::Pinned
        } else if self.workspace().is_some() && self.cards().iter().any(here) {
            Kin::Here
        } else if day == Some(today) {
            Kin::Today
        } else if day.zip(today.add_days(-7)).is_some_and(|(d, w)| d > w) {
            Kin::Week
        } else {
            Kin::Earlier
        }
    }

    fn kin_name(&self, kin: Kin) -> SharedString {
        match kin {
            Kin::Pinned => "Pinned".into(),
            Kin::Here => {
                let here = self.workspace();
                let mut open = self.store.state.places.active.iter();
                match open.find(|w| Some(w.id) == here) {
                    Some(w) if w.day.is_none() && !w.name.is_empty() => w.name.clone().into(),
                    _ => "In this workspace".into(),
                }
            }
            Kin::Today => "Today".into(),
            Kin::Week => "Last 7 days".into(),
            Kin::Earlier => "Earlier".into(),
        }
    }

    /// The notes in the order they are read.
    pub(super) fn sort_notes(&mut self) {
        let mut items = std::mem::take(&mut self.places.books.items);
        if self.places.books.search.is_empty() && !self.places.books.trash {
            items.sort_by_key(|n| self.kin(n));
        }
        self.places.books.items = items;
    }

    /// Leaves what stands over the list, one thing at a time. Whether there
    /// was something to leave.
    pub(in crate::shell::places) fn leave_note(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let b = &mut self.places.books;
        if let Some((_, range, _)) = b.doc.as_mut().and_then(|d| d.linking.take()) {
            self.end_link(range, w, cx);
        } else if b.folder.is_some() {
            b.end_folder(&mut self.places.hands.notes.line);
            self.focus_at(At::Notes, w, cx);
        } else if b.trash || b.mentions.is_some() || b.narrow && !b.lists() {
            self.show_notes(w, cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    /// Goes from an open note back to all of them.
    pub(super) fn show_notes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.places.books;
        b.menu = true;
        if b.trash || b.mentions.is_some() {
            b.trash = false;
            b.mentions = None;
            b.items.clear();
            self.list_notes(false, w, cx);
        }
        self.places.hands.notes.cursor = self.places.books.current_note();
        self.focus_at(At::Notes, w, cx);
        cx.notify();
    }

    pub(in crate::shell) fn start_note(
        &mut self,
        title: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let b = &mut self.places.books;
        b.trash = false;
        b.mentions = None;
        self.clear_line(At::Notes, w, cx);
        if title.is_empty() {
            self.blank_note(w, cx)
        } else {
            self.read_note(command(format!("# {title}\n")), w, cx);
        }
    }

    pub(super) fn note_list(
        &mut self,
        side: bool,
        // How wide it stands alone, without a note beside it.
        alone: Option<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.sort_notes();
        let folder = self.places.books.folder.is_some();
        let whole = self.places.open == Some(super::super::Panel::Notes);
        let line = self.line(
            At::Notes,
            "Find a note, or start one",
            Self::note_enter,
            window,
            cx,
        );
        let look = cx.look();
        let b = &self.places.books;
        let whole_list = !b.trash && b.mentions.is_none();
        let title = if b.trash {
            "Removed notes"
        } else if b.mentions.is_some() {
            "Where it is mentioned"
        } else {
            "Notes"
        };
        let head = self
            .first_line(side)
            .gap(space::s4())
            .when(!whole_list, |el| el.pl(space::s2()))
            .when(!whole_list, |el| {
                el.child(
                    icon("all-notes", Sign::Back, "All notes")
                        .on_press(act(cx, |s, w, cx| s.show_notes(w, cx))),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .step(if side || !whole_list {
                        text::title()
                    } else {
                        text::heading()
                    })
                    .text_color(look.ink.primary)
                    .child(title),
            )
            .when(whole_list, |el| {
                el.child(
                    icon("new-note", Sign::Rename, "New note")
                        .on_press(act(cx, |s, w, cx| s.start_note("", w, cx))),
                )
            })
            .child(
                icon("notes-more", Sign::More, "More")
                    .on(self.menu_subject(cx) == Some(Subject::Notes))
                    .on_open(act_at(cx, |s, at, w, cx| {
                        s.open_menu(Subject::Notes, at, w, cx)
                    })),
            )
            .when(side && !whole, |el| {
                el.child(
                    place::split_button("whole-notes", true)
                        .on_press(act(cx, |s, _, cx| s.split_panel(Panel::Notes, cx))),
                )
            });
        let hears = self.hears();
        let into = line.clone();
        let field = (whole_list && !folder).then(|| {
            let compose = Compose::new(&line, "Find a note, or start one")
                .sign(Sign::Search)
                .quiet(side);
            let empty = hears || b.search.is_empty();
            let compose = if side && empty {
                compose.end(
                    icon(
                        "dictate-note",
                        Sign::Speak,
                        if hears { "Stop dictating" } else { "Dictate" },
                    )
                    .size(ButtonSize::Small)
                    .on(hears)
                    .on_press(act(cx, move |s, w, cx| {
                        into.update(cx, |line, cx| line.focus(w, cx));
                        s.toggle_voice(w, cx);
                    })),
                )
            } else {
                compose
            };
            div()
                .flex_none()
                .py(space::s4())
                .capture_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                    if e.keystroke.key == "down" && !e.keystroke.modifiers.modified() {
                        s.focus_at(At::Notes, w, cx);
                        s.note_move(1, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(compose)
        });
        if let Some(room) = alone
            && self.nothing_written()
            && b.listing.is_none()
            && b.error.is_none()
        {
            // The middle has the papers where the card has the list.
            let papers = (!side || !whole).then(|| self.blank_papers(room, cx));
            return div()
                .flex()
                .flex_col()
                .h_full()
                .min_w_0()
                .child(head)
                .children(field)
                .children(papers.map(|el| div().flex_1().min_h_0().child(el)))
                .into_any_element();
        }
        let mut rows = div()
            .id("note-index")
            .role(gpui::Role::List)
            .aria_label("Notes")
            .overflow_y_scroll()
            .track_scroll(&self.places.hands.notes.scroll)
            .min_h_0()
            .flex_1()
            .pb(space::s16());
        let mut last = None;
        for (i, note) in b.items.iter().enumerate() {
            let kin = (whole_list && b.search.is_empty()).then(|| self.kin(note));
            if let Some(kin) = kin.filter(|k| Some(*k) != last) {
                last = Some(kin);
                rows = rows.child(div().ml(-space::s4()).child(GroupHead::new(
                    ("kin", i),
                    self.kin_name(kin),
                    0,
                )));
            }
            rows = rows.child(self.note_row(i, note, side && !whole, window, cx));
        }
        let find = b.search.trim().to_owned();
        if whole_list && !find.is_empty() {
            let name = format!("Start “{find}”");
            let keys = match (b.items.is_empty(), cfg!(windows)) {
                (true, true) => "Enter",
                (true, false) => "↩",
                (false, true) => "Ctrl Enter",
                (false, false) => "⌘↩",
            };
            rows = rows.child(
                MenuItem::new("start-named", name)
                    .sign(Sign::Add)
                    .keys(keys)
                    .on_press(act(cx, move |s, w, cx| s.start_note(&find, w, cx))),
            );
        } else if !whole_list && b.items.is_empty() && b.listing.is_none() && b.error.is_none() {
            let (name, about) = if b.trash {
                (
                    "Nothing removed",
                    "Removed notes can be put back from here.",
                )
            } else {
                (
                    "Mentioned nowhere yet",
                    "Type @ in another note to mention this one.",
                )
            };
            rows = rows.child(Empty::new(name, about));
        }
        if b.next.is_some() {
            rows = rows.child(
                Button::new("more-notes", "Earlier notes")
                    .size(ButtonSize::Small)
                    .kind(ButtonKind::Bare)
                    .on_press(act(cx, |s, w, cx| s.list_notes(true, w, cx))),
            )
        }
        div()
            .flex()
            .flex_col()
            .h_full()
            .min_w_0()
            .child(head)
            .children(field)
            .child(rows)
            .into_any_element()
    }

    fn note_row(
        &self,
        i: usize,
        note: &NoteSummary,
        side: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let b = &self.places.books;
        let id = note.id.clone();
        let resource = ResourceId::parse(&note.id);
        let today = self.today();
        let keys = self
            .places
            .hands
            .notes
            .focus
            .as_ref()
            .is_some_and(|f| f.is_focused(window));
        let open = !side && b.doc.as_ref().is_some_and(|d| d.summary.id == note.id);
        let cursor = keys && resource.is_some() && self.places.hands.notes.cursor == resource;
        let about = resource.is_some_and(|id| self.menu_subject(cx) == Some(Subject::Note(id)));
        let marked = open || cursor || about;
        // Today it is the hour that tells them apart.
        let day = Self::note_time(note).and_then(|at| {
            let day = local_date(&at)?;
            Some(if day == today {
                clock(at.hour() as u16 * 60 + at.minute() as u16)
            } else {
                say_day(day, today)
            })
        });
        let folder = note.path.rsplit_once('/').map(|(dir, _)| dir.to_owned());
        let plain = note.title.is_empty()
            || note
                .title
                .strip_prefix("Untitled")
                .is_some_and(|rest| rest.chars().all(|c| c == ' ' || c.is_ascii_digit()));
        let (title, preview) = match (plain, note.preview.is_empty()) {
            (true, true) => ("New note", ""),
            // A note with no title goes by its first words.
            (true, false) => (note.preview.as_str(), ""),
            (false, _) => (note.title.as_str(), note.preview.as_str()),
        };
        let title = SharedString::from(title.to_owned());
        let preview = SharedString::from(preview.to_owned());
        let small = |ink| div().step(text::small()).text_color(ink);
        let trashed = note.trashed;
        div()
            .id(("note", i))
            .role(gpui::Role::ListItem)
            .aria_label(title.clone())
            .w_full()
            .flex()
            .flex_col()
            .px(space::s8())
            .py(space::s6())
            .rounded(radius::row())
            .cursor_pointer()
            .when(marked, |el| el.bg(look.fill.quiet))
            .when(!marked, |el| el.hover(|el| el.bg(look.fill.quiet_hover)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .one_line()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(title),
                    )
                    .children(day.map(|day| small(look.ink.tertiary).flex_none().child(day)))
                    .when(trashed, |el| {
                        let id = id.clone();
                        el.child(
                            Button::new(("note-back", i), "Put back")
                                .size(ButtonSize::Small)
                                .kind(ButtonKind::Bare)
                                .on_press(act(cx, move |s, w, cx| {
                                    let id = id.clone();
                                    s.book_action(Book::Call(Call::Restore { id }), w, cx)
                                })),
                        )
                    }),
            )
            .children((folder.is_some() || !preview.is_empty()).then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap(space::s6())
                    .children(folder.map(|dir| {
                        small(look.ink.secondary)
                            .flex_none()
                            .max_w(size::menu_wide() / 2.)
                            .one_line()
                            .child(dir)
                    }))
                    .child(small(look.ink.tertiary).min_w_0().one_line().child(preview))
            }))
            .on_click(cx.listener(move |s, _, w, cx| {
                s.places.hands.notes.cursor = resource;
                if trashed {
                    s.focus_at(At::Notes, w, cx);
                    cx.notify();
                } else {
                    s.read_note(Call::Get { id: id.clone() }, w, cx)
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, event: &gpui::MouseDownEvent, w, cx| {
                    if let Some(id) = resource.filter(|_| !trashed) {
                        s.open_menu(Subject::Note(id), event.position, w, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .into_any_element()
    }

    pub(super) fn note_move(&mut self, step: isize, cx: &mut Context<Self>) {
        let items = &self.places.books.items;
        let ids: Vec<_> = items
            .iter()
            .filter_map(|n| ResourceId::parse(&n.id))
            .collect();
        let at = ids
            .iter()
            .position(|id| Some(*id) == self.places.hands.notes.cursor);
        let next = at
            .map_or(0, |i| i.saturating_add_signed(step))
            .min(ids.len().saturating_sub(1));
        self.places.hands.notes.cursor = ids.get(next).copied();
        cx.notify();
    }

    /// The line over an open note.
    pub(super) fn note_head(&self, side: bool, folded: bool, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let b = &self.places.books;
        let id = b.current_note();
        let folder = b
            .doc
            .as_ref()
            .and_then(|d| d.summary.path.rsplit_once('/'))
            .map(|(dir, _)| dir.to_owned());
        let page = self.front_page().filter(|_| id.is_some());
        self.first_line(side)
            .gap(space::s4())
            .pl(space::s2())
            .when(folded, |el| {
                el.child(
                    icon("back-to-notes", Sign::Back, "All notes")
                        .help_keys("Esc")
                        .on_press(act(cx, |s, w, cx| s.show_notes(w, cx))),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .children(folder),
            )
            .children(page.map(|card| {
                icon("page-to-note", Sign::Link, "Put this page in the note")
                    .on_press(act(cx, move |s, w, cx| s.page_to_note(card, w, cx)))
            }))
            .children(id.map(|id| {
                icon("note-more", Sign::More, "More")
                    .help_keys(if cfg!(windows) { "Shift F10" } else { "⇧F10" })
                    .on(self.menu_subject(cx) == Some(Subject::Note(id)))
                    .on_open(act_at(cx, move |s, at, w, cx| {
                        s.open_menu(Subject::Note(id), at, w, cx)
                    }))
            }))
            .child(
                place::split_button("beside-notes", side)
                    .on_press(act(cx, |s, _, cx| s.split_panel(Panel::Notes, cx))),
            )
            .into_any_element()
    }

    /// What went wrong with the open note, and the ways out.
    pub(super) fn note_trouble(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let b = &self.places.books;
        let dirty = b.doc.as_ref().is_some_and(|d| d.dirty);
        let button =
            |key: &'static str, name: &'static str| Button::new(key, name).size(ButtonSize::Small);
        let (words, ways): (SharedString, Vec<Button>) = if let Some(other) = &b.conflict {
            let there = if other.summary.preview.is_empty() {
                other.summary.title.clone()
            } else {
                other.summary.preview.clone()
            };
            (
                format!("This note was also changed somewhere else, where it says “{there}”.")
                    .into(),
                vec![
                    button("mine", "Keep mine").on_press(act(cx, |s, _, cx| {
                        let b = &mut s.places.books;
                        if let (Some(d), Some(other)) = (&mut b.doc, b.conflict.take()) {
                            d.summary = other.summary;
                            b.error = None;
                            s.save_note(cx)
                        }
                    })),
                    button("disk", "Take the other").on_press(act(cx, |s, _, cx| {
                        let b = &mut s.places.books;
                        if let Some(other) = b.conflict.take() {
                            b.doc = Some(Document::new(other));
                            b.error = None;
                            cx.notify()
                        }
                    })),
                    button("both", "Keep both").on_press(act(cx, |s, _, cx| {
                        let b = &mut s.places.books;
                        b.conflict = None;
                        b.copy = true;
                        b.error = None;
                        s.save_note(cx)
                    })),
                ],
            )
        } else {
            let retry = button("retry-notes", "Try again").on_press(act(cx, |s, w, cx| {
                if s.places.books.doc.as_ref().is_some_and(|d| d.dirty) {
                    s.save_note(cx)
                } else {
                    s.places.books.error = None;
                    s.list_notes(false, w, cx)
                }
            }));
            let copy = button("save-copy", "Save a copy").on_press(act(cx, |s, _, cx| {
                s.places.books.copy = true;
                s.save_note(cx);
            }));
            let mut ways = vec![retry];
            if dirty && !b.copy {
                ways.push(copy);
            }
            (b.error?.into(), ways)
        };
        Some(
            div()
                .flex_none()
                .w_full()
                .max_w(Self::note_width() + space::s12() * 2.)
                .mx_auto()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(space::s8())
                .my(space::s4())
                .p(space::s12())
                .bg(look.tone.raised)
                .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
                .step(text::body())
                .text_color(look.ink.primary)
                .child(div().flex_grow(1.).max_w_full().child(words))
                .child(div().flex().flex_wrap().gap(space::s8()).children(ways))
                .into_any_element(),
        )
    }

    pub(in crate::shell) fn render_notes_menu(&self, cx: &Context<Self>) -> Option<Menu> {
        let trash = self.places.books.trash;
        let turn = self
            .item(
                "removed-notes",
                if trash { "All notes" } else { "Removed notes" },
                cx,
                move |s, w, cx| {
                    let b = &mut s.places.books;
                    b.trash = !trash;
                    b.mentions = None;
                    b.menu = true;
                    b.items.clear();
                    s.clear_line(At::Notes, w, cx);
                    s.list_notes(false, w, cx);
                    cx.notify()
                },
            )
            .sign(if trash { Sign::Note } else { Sign::Delete });
        let new = self
            .item("start-note", "New note", cx, |s, w, cx| {
                s.start_note("", w, cx)
            })
            .sign(Sign::Rename);
        Some(
            Menu::new("notes-menu", size::menu_choices())
                .group(vec![new])
                .group(vec![turn]),
        )
    }

    pub(in crate::shell) fn render_note_menu(
        &self,
        note: ResourceId,
        cx: &Context<Self>,
    ) -> Option<Menu> {
        let b = &self.places.books;
        let id = note.to_string();
        let doc = b.doc.as_ref().map(|d| &d.summary);
        let summary = b
            .items
            .iter()
            .chain(doc)
            .find(|n| n.id == id && !n.trashed)?;
        let pinned = summary.pinned;
        let here = summary.path.rsplit_once('/').map(|(dir, _)| dir.to_owned());
        let call =
            |key: &'static str,
             name: &'static str,
             sign,
             run: fn(&mut Self, String, &mut Window, &mut Context<Self>)| {
                let id = id.clone();
                self.item(key, name, cx, move |s, w, cx| run(s, id.clone(), w, cx))
                    .sign(sign)
            };
        let pin = {
            let id = id.clone();
            self.item(
                "pin-note",
                if pinned { "Unpin" } else { "Pin to the top" },
                cx,
                move |s, w, cx| {
                    let (id, pinned) = (id.clone(), !pinned);
                    s.book_action(Book::Call(Call::SetPinned { id, pinned }), w, cx)
                },
            )
            .sign(Sign::Pushpin)
        };
        let place = self
            .item(
                "place-note",
                "Put in this workspace",
                cx,
                move |s, w, cx| s.book_action(Book::Place(note), w, cx),
            )
            .sign(Sign::Canvas);
        let mut folders: Vec<_> = b
            .items
            .iter()
            .filter_map(|n| Some(n.path.rsplit_once('/')?.0.to_owned()))
            .collect();
        folders.sort();
        folders.dedup();
        let to = |key: String, name: String, folder: String| {
            let id = id.clone();
            self.item(SharedString::from(key), name, cx, move |s, w, cx| {
                s.book_action(Book::File(id.clone(), folder.clone()), w, cx)
            })
        };
        let known: Vec<_> = folders
            .into_iter()
            .map(|dir| {
                let item = to(format!("folder-{dir}"), dir.clone(), dir.clone()).sign(Sign::Folder);
                if Some(&dir) == here.as_ref() {
                    item.ticked()
                } else {
                    item
                }
            })
            .collect();
        let mut inside = Menu::new("folder-menu", size::menu_choices());
        if !known.is_empty() {
            inside = inside.group(known);
        }
        let mut more = vec![call(
            "new-folder",
            "New folder",
            Sign::Add,
            |s, id, w, cx| {
                s.places.books.folder = Some(id);
                s.places.books.before_folder = s.places.hands.notes.line.take();
                s.line(At::Notes, "Name the folder", Self::note_enter, w, cx);
                s.focus_line(At::Notes, w, cx);
                cx.notify()
            },
        )];
        if here.is_some() {
            more.push(to("no-folder".into(), "No folder".into(), String::new()).sign(Sign::Close));
        }
        let folder = self
            .item("note-folder", "Folder", cx, |_, _, _| {})
            .sign(Sign::Folder)
            .end(here.unwrap_or_default())
            .opens(inside.group(more));
        let mentions = call(
            "note-mentions",
            "Where it is mentioned",
            Sign::Link,
            |s, id, w, cx| {
                let b = &mut s.places.books;
                b.mentions = Some(id);
                b.trash = false;
                b.menu = true;
                b.items.clear();
                s.list_notes(false, w, cx);
                cx.notify()
            },
        );
        let file = call(
            "note-file",
            if cfg!(windows) {
                "Show in Explorer"
            } else {
                "Show in Finder"
            },
            Sign::File,
            |s, id, _, cx| s.locate_note(id, cx),
        );
        let remove = call("remove-note", "Remove", Sign::Delete, |s, id, w, cx| {
            let b = &s.places.books;
            let busy = b
                .doc
                .as_ref()
                .is_some_and(|d| d.summary.id == id && d.dirty)
                || b.saving.is_some();
            if busy {
                return s.notice("It is still being saved. Try again in a moment.", cx);
            }
            s.book_action(Book::Call(Call::Trash { id }), w, cx)
        })
        .danger();
        Some(
            Menu::new("note-menu", size::menu_wide())
                .group(vec![pin, folder, place])
                .group(vec![mentions, file])
                .group(vec![remove]),
        )
    }

    /// The page in front goes into the open note, where one writes.
    fn page_to_note(&mut self, card: p::CardId, w: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = self.card_url(card).filter(|url| p::valid_url(url)) else {
            return;
        };
        let Some(d) = &mut self.places.books.doc else {
            return;
        };
        if url.contains(['<', '>']) || url.contains(char::is_whitespace) {
            return;
        }
        let row = d.row.min(d.body.lines_len() - 1);
        let written = d.input.is_some();
        let at = if written {
            d.body.line_end_offset(row)
        } else {
            d.body.len()
        };
        let row = d.body.offset_to_point(at).row;
        let bare = d.body.line_len(row) == 0;
        let words = if bare {
            format!("<{url}>\n")
        } else {
            format!("\n<{url}>\n")
        };
        if !d.change(at..at, &words, false) {
            return self.notice("This note is too long", cx);
        }
        self.paragraph(row + 2 - usize::from(bare), 0, w, cx);
        self.save_note(cx);
    }

    pub(super) fn note_width() -> Pixels {
        text::reading().size * 38.
    }

    /// The name of a new folder, asked where the list has its field.
    pub(super) fn folder_line(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.places.books.folder.as_ref()?;
        let line = self.line(At::Notes, "Name the folder", Self::note_enter, window, cx);
        Some(
            div()
                .flex_none()
                .py(space::s4())
                .child(Compose::new(&line, "Name the folder").sign(Sign::Folder))
                .into_any_element(),
        )
    }

    /// Something that stands for a mentioned thing.
    pub(super) fn piece_sign(kind: &str) -> Sign {
        match kind {
            "page" => Sign::Page,
            "image" => Sign::Picture,
            "note" => Sign::Note,
            "task" => Sign::Task,
            _ => Sign::Canvas,
        }
    }

    /// A page that stands in a note on a line of its own, as it is now.
    pub(super) fn page_in_note(
        &self,
        row: usize,
        url: &str,
        card: Option<p::CardId>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let site: SharedString = crate::media::site_name(url).unwrap_or_default().into();
        let host = crate::media::site(url);
        let board = self.board.borrow();
        let known = card.and_then(|id| Some((id, board.faces.get(&id)?)));
        let title = known
            .map(|(_, face)| face.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| site.clone());
        let picture = card.and_then(|id| board.media.picture(id));
        let watched = card.and_then(|id| board.watches.get(&id).cloned());
        let icon = match card {
            Some(id) => board.icon(id, host.as_deref()),
            None => host.as_deref().and_then(|site| board.site_icon(site)),
        };
        drop(board);
        let high = size::table_row() + space::s16();
        let front: AnyElement = match picture {
            Some(picture) => gpui::img(picture)
                .w(high * 1.25)
                .h(high)
                .flex_none()
                .object_fit(gpui::ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(high)
                .h(high)
                .child(self.page_mark(icon.clone(), &site, size::icon_l(), cx))
                .into_any_element(),
        };
        let target = match card {
            Some(id) => format!("page:{id}"),
            None => url.to_owned(),
        };
        div()
            .id(("page-in-note", row))
            .role(gpui::Role::Link)
            .aria_label(format!("{title}, {site}"))
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .group("page-in-note")
            .my(space::s4())
            .relative()
            .w_full()
            .h(high)
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(look.tone.raised)
            .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
            .cursor_pointer()
            .child(front)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(space::s12())
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(title),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::s6())
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child(self.page_mark(icon, &site, size::ring_m(), cx))
                            .child(div().min_w_0().one_line().child(site)),
                    ),
            )
            .children(watched.map(|value| {
                div()
                    .flex_none()
                    .max_w(size::menu_choices() / 2.)
                    .pr(space::s12())
                    .one_line()
                    .step(text::label())
                    .figures()
                    .text_color(look.ink.primary)
                    .child(value)
            }))
            .child(
                div()
                    // Over the words, which have the room until then.
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .flex()
                    .items_center()
                    .px(space::s8())
                    .bg(look.tone.raised)
                    .invisible()
                    .group_hover("page-in-note", |el| el.visible())
                    .child(
                        icon_small(("page-out", row), Sign::Close, "Take it out of the note")
                            .on_press(act(cx, move |s, _, cx| {
                                cx.stop_propagation();
                                s.drop_line(row, cx)
                            })),
                    ),
            )
            .on_click(cx.listener(move |s, _, w, cx| s.reference(&target, w, cx)))
            .into_any_element()
    }

    pub(super) fn drop_line(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(d) = &mut self.places.books.doc else {
            return;
        };
        if row >= d.body.lines_len() {
            return;
        }
        let from = d.body.line_start_offset(row);
        let to = (d.body.line_end_offset(row) + 1).min(d.body.len());
        d.input = None;
        if d.change(from..to, "", false) {
            self.save_note(cx);
        }
        cx.notify();
    }

    pub(super) fn empty_note(&self, cx: &Context<Self>) -> AnyElement {
        let b = &self.places.books;
        if b.opening.is_some() || b.listing.is_some() || b.error.is_some() {
            return div().into_any_element();
        }
        Empty::new(
            "No note open",
            "Choose one from the list, or start a new one.",
        )
        .action(
            Button::new("start-note", "New note")
                .on_press(act(cx, |s, w, cx| s.start_note("", w, cx))),
        )
        .into_any_element()
    }

    pub(super) fn popped(&self, depth: Depth, cx: &Context<Self>) -> gpui::Div {
        let look = cx.look();
        div()
            .occlude()
            .bg(look.tone.overlay)
            .shadow(look.shadow(depth))
            .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
            .p(size::menu_pad())
    }

    pub(super) fn piece_glyph(kind: &str, cx: &Context<Self>) -> Glyph {
        Glyph::new(Self::piece_sign(kind))
            .size(size::icon_s())
            .color(cx.look().ink.secondary)
    }
}

fn icon_small(
    key: impl Into<gpui::ElementId>,
    sign: Sign,
    name: impl Into<SharedString>,
) -> Button {
    Button::icon(key, sign, name)
        .size(ButtonSize::Small)
        .kind(ButtonKind::Bare)
}
