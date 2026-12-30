//! The notes there are, the head of an open one, and what can be done with
//! them.
use super::super::{
    act, act_at,
    words::{clock, local_date, say_day},
};
use super::*;
use crate::shell::menu::Subject;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, HighlightStyle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledText,
};
use zephium_core::notes::NoteGlance;
use zephium_core::tasks::Date;
use zephium_ui::{
    parts::{
        beside::{self, Find, Top},
        place::{self, Compose, Empty},
        Button, ButtonKind, ButtonSize, Menu, MenuItem, Typed as _,
    },
    sign::{Glyph, Sign},
    tokens::{radius, size, space, text, ActiveLook as _},
};

/// What a note is called, and what more is said of it.
pub(crate) fn said<'a>(title: &'a str, preview: &'a str) -> (&'a str, &'a str) {
    let plain = title.is_empty()
        || title
            .strip_prefix("Untitled")
            .is_some_and(|rest| rest.chars().all(|c| c == ' ' || c.is_ascii_digit()));
    match (plain, preview.is_empty()) {
        (true, true) => ("New note", ""),
        // A note with no title goes by its first words.
        (true, false) => (preview, ""),
        (false, _) => (title, preview),
    }
}

fn icon(key: &'static str, sign: Sign, label: &'static str) -> Button {
    Button::icon(key, sign, label).kind(ButtonKind::Bare)
}

/// Where the words that were looked for begin and end, each at the beginning
/// of a word.
fn found_at(text: &str, find: &str) -> Vec<std::ops::Range<usize>> {
    let words: Vec<_> = find.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut fresh = true;
    let mut until = 0;
    for (at, c) in text.char_indices() {
        let begins = std::mem::replace(&mut fresh, !c.is_alphanumeric()) && c.is_alphanumeric();
        if !begins || at < until {
            continue;
        }
        let long = words.iter().filter_map(|word| {
            let mut left = word.chars().peekable();
            for (n, c) in text[at..].char_indices() {
                if left.peek().is_none() {
                    return Some(n);
                }
                for c in c.to_lowercase() {
                    if left.next() != Some(c) {
                        return None;
                    }
                }
            }
            left.peek().is_none().then_some(text.len() - at)
        });
        if let Some(long) = long.max() {
            until = at + long;
            found.push(at..until);
        }
    }
    found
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
        if self.leave_link(w, cx) {
            cx.notify();
            return true;
        }
        let b = &mut self.places.books;
        if b.folder.is_some() {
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
        // It stands without a note beside it.
        alone: bool,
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
        let inset = if side {
            self.side_inset()
        } else {
            gpui::Pixels::ZERO
        };
        let back = if b.trash || !whole_list {
            "All notes"
        } else {
            title
        };
        let head = Top::new(back, inset).large(!side && whole_list);
        let head = if whole_list {
            head.end(
                icon("new-note", Sign::Rename, "New note")
                    .help_keys("N")
                    .on_press(act(cx, |s, w, cx| s.start_note("", w, cx))),
            )
        } else {
            head.back(act(cx, |s, w, cx| s.show_notes(w, cx)))
        };
        let head = head.end(
            icon("notes-more", Sign::More, "More")
                .on(self.menu_subject(cx) == Some(Subject::Notes))
                .on_open(act_at(cx, |s, at, w, cx| {
                    s.open_menu(Subject::Notes, at, w, cx)
                })),
        );
        let head = if side && !whole {
            head.end(
                place::split_button("whole-notes", true)
                    .on_press(act(cx, |s, _, cx| s.split_panel(Panel::Notes, cx))),
            )
        } else {
            head
        };
        let hears = self.hears();
        let into = line.clone();
        let field = (whole_list && !folder).then(|| {
            let find = Find::new(&line, "Find a note, or start one");
            let find = if hears || b.search.is_empty() {
                let name = if hears { "Stop dictating" } else { "Dictate" };
                find.end(
                    icon("dictate-note", Sign::Speak, name)
                        .size(ButtonSize::Small)
                        .on(hears)
                        .on_press(act(cx, move |s, w, cx| {
                            into.update(cx, |line, cx| line.focus(w, cx));
                            s.toggle_voice(w, cx);
                        })),
                )
            } else {
                find
            };
            div()
                .flex_none()
                .pt(space::s4())
                .pb(space::s4())
                .capture_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                    if e.keystroke.key == "down" && !e.keystroke.modifiers.modified() {
                        s.focus_at(At::Notes, w, cx);
                        s.note_move(1, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(find)
        });
        if alone && self.nothing_written() && b.listing.is_none() && b.note.error.is_none() {
            // The middle has the page where the card has the list.
            let page = (!side || !whole).then(|| self.blank_page(space::s8(), cx));
            return div()
                .flex()
                .flex_col()
                .h_full()
                .min_w_0()
                .child(head)
                .gap(space::s12())
                .children(page.map(|el| div().flex_1().min_h_0().child(el)))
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
            .when(!whole_list, |el| el.child(self.list_title(title, &look)))
            .pb(space::s16());
        let mut last = None;
        for (i, note) in b.items.iter().enumerate() {
            let kin = (whole_list && b.search.is_empty()).then(|| self.kin(note));
            if let Some(kin) = kin.filter(|k| Some(*k) != last) {
                last = Some(kin);
                rows = rows.child(beside::part(self.kin_name(kin), 0, None, &look));
            }
            rows = rows.child(self.note_row(i, note, side && !whole, whole_list, window, cx));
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
        } else if !whole_list && b.items.is_empty() && b.listing.is_none() && b.note.error.is_none()
        {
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
        // Among all there are, and not some of them.
        whole: bool,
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
        let open = !side && b.note.doc.as_ref().is_some_and(|d| d.summary.id == note.id);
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
        let (title, preview) = said(&note.title, &note.preview);
        let title = SharedString::from(title.to_owned());
        let find = if whole { b.search.trim() } else { "" };
        let marked_words = HighlightStyle {
            color: Some(look.ink.primary),
            background_color: Some(look.marked),
            ..Default::default()
        };
        let trashed = note.trashed;
        let glance = &note.glance;
        // When it was written, and then how it goes on.
        let shown = glance.found.as_deref().unwrap_or(preview);
        let day = day.unwrap_or_default();
        let mut said = day.clone();
        if !shown.is_empty() {
            said.push_str("   ");
        }
        let from = said.len();
        said.push_str(shown);
        let mut faces = vec![(
            0..day.len(),
            HighlightStyle {
                color: Some(look.ink.secondary),
                ..Default::default()
            },
        )];
        let marks = found_at(shown, find).into_iter();
        faces.extend(marks.map(|at| (from + at.start..from + at.end, marked_words)));
        let name = StyledText::new(title.clone()).with_highlights(
            found_at(&title, find)
                .into_iter()
                .map(|at| (at, marked_words)),
        );
        let fact = |sign: Sign, said: String| {
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(space::s4())
                .child(
                    Glyph::new(sign)
                        .size(size::ring_m())
                        .color(look.ink.tertiary),
                )
                .child(div().min_w_0().one_line().child(said))
        };
        let mut facts = Vec::new();
        if glance.lines > 0 {
            let said = format!("{}/{}", glance.ticked, glance.lines);
            facts.push(fact(Sign::Task, said).flex_none());
        }
        facts.extend(folder.map(|dir| fact(Sign::Folder, dir)));
        let face = self.note_face(&id, glance.face.as_deref());
        div()
            .id(("note", i))
            .role(gpui::Role::ListItem)
            .aria_label(title.clone())
            .relative()
            .w_full()
            .flex()
            .flex_none()
            .items_start()
            .gap(space::s12())
            .px(space::s8())
            .py(space::s8())
            .rounded(radius::groove())
            .cursor_pointer()
            .when(marked, |el| el.bg(look.fill.slip))
            .when(!marked, |el| el.hover(|el| el.bg(look.fill.quiet)))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .flex_col()
                    .gap(space::s2())
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(name),
                    )
                    .child(
                        div()
                            .lines(if glance.found.is_some() || facts.is_empty() {
                                2
                            } else {
                                1
                            })
                            .step(text::small())
                            .figures()
                            .text_color(look.ink.tertiary)
                            .child(StyledText::new(said).with_highlights(faces)),
                    )
                    .when(!facts.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(space::s8())
                                .pt(space::s2())
                                .step(text::small())
                                .figures()
                                .text_color(look.ink.tertiary)
                                .children(facts),
                        )
                    }),
            )
            .children(face.map(|picture| {
                let side = size::table_row() + space::s4();
                beside::thumb(
                    Some(picture),
                    div().into_any_element(),
                    (side, side),
                    radius::row(),
                    &look,
                )
            }))
            .when(trashed, |el| {
                let id = id.clone();
                el.child(
                    Button::new(("note-back", i), "Put back")
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |s, w, cx| {
                            let id = id.clone();
                            s.book_action(Book::Call(Call::Restore { id }), w, cx)
                        })),
                )
            })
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

    /// What these notes are, where not all of them are here.
    fn list_title(&self, title: &'static str, look: &zephium_ui::tokens::Look) -> gpui::Div {
        div()
            .px(space::s8())
            .pt(space::s4())
            .pb(space::s8())
            .step(text::heading())
            .text_color(look.ink.primary)
            .child(title)
    }

    /// Reads the pictures that lie in the words of the notes in the list, one
    /// after the other, and keeps them as small as they are shown.
    pub(super) fn read_faces(&mut self, cx: &mut Context<Self>) {
        const MOST: usize = 64;
        let b = &mut self.places.books;
        if b.face_reads.is_some() {
            return;
        }
        let own =
            |note: &&NoteSummary| note.glance.face.as_deref() == Some(NoteGlance::OWN_PICTURE);
        let next = b.items.iter().filter(own).take(MOST).find(|note| {
            let known = b.faces.get(&note.id);
            known.is_none_or(|(changed, _)| *changed != note.revision)
        });
        let Some((id, changed)) = next.map(|note| (note.id.clone(), note.revision.clone())) else {
            return;
        };
        let read = self.book(Book::Call(Call::Get { id: id.clone() }));
        let side = (f32::from(size::table_row()) * 3.) as u32;
        self.places.books.face_reads = Some(cx.spawn(async move |weak, cx| {
            let text = match read.await {
                Ok(Reply::Record { record }) => Some(record.markdown),
                _ => None,
            };
            let picture = cx.background_executor().spawn(async move {
                use base64::Engine as _;
                let text = text?;
                let (_, data) = text.split_once("](data:image/")?;
                let (_, data) = data.split_once(";base64,")?;
                let (data, _) = data.split_once(')')?;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .ok()?;
                crate::media::decode(&bytes, side).map(std::sync::Arc::new)
            });
            let picture = picture.await;
            let _ = weak.update(cx, |s, cx| {
                let b = &mut s.places.books;
                b.face_reads = None;
                let gone = b.faces.insert(id, (changed, picture));
                if let Some(old) = gone.and_then(|(_, old)| old) {
                    cx.drop_image(old, None);
                }
                cx.notify();
            });
        }));
    }

    /// The picture of the first page or image in a note.
    fn note_face(&self, id: &str, face: Option<&str>) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let face = face?;
        if face == NoteGlance::OWN_PICTURE {
            return self.places.books.faces.get(id)?.1.clone();
        }
        let board = self.board.borrow();
        let card = match face.split_once(':')? {
            ("page" | "image", id) => p::CardId::parse(id)?,
            _ => {
                let mut cards = self.cards().iter();
                cards.find(|c| self.store.address(c.id) == Some(face))?.id
            }
        };
        board
            .media
            .clear_picture(card)
            .or_else(|| board.media.picture(card))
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
            .note
            .doc
            .as_ref()
            .and_then(|d| d.summary.path.rsplit_once('/'))
            .map(|(dir, _)| dir.to_owned());
        let page = self.front_page().filter(|_| id.is_some());
        let link = page.map(|card| {
            icon("page-to-note", Sign::Link, "Put this page in the note")
                .on_press(act(cx, move |s, w, cx| s.page_to_note(card, w, cx)))
        });
        let more = id.map(|id| {
            icon("note-more", Sign::More, "More")
                .help_keys(if cfg!(windows) { "Shift F10" } else { "⇧F10" })
                .on(self.menu_subject(cx) == Some(Subject::Note(id)))
                .on_open(act_at(cx, move |s, at, w, cx| {
                    s.open_menu(Subject::Note(id), at, w, cx)
                }))
        });
        let split = place::split_button("beside-notes", side)
            .on_press(act(cx, |s, _, cx| s.split_panel(Panel::Notes, cx)));
        if folded {
            let inset = if side {
                self.side_inset()
            } else {
                gpui::Pixels::ZERO
            };
            let mut top = Top::new("Notes", inset).back(act(cx, |s, w, cx| s.show_notes(w, cx)));
            for button in link.into_iter().chain(more) {
                top = top.end(button);
            }
            return top.end(split).into_any_element();
        }
        self.first_line(side)
            .gap(space::s4())
            .pl(space::s2())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .children(folder),
            )
            .children(link)
            .children(more)
            .child(split)
            .into_any_element()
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
        let doc = b.note.doc.as_ref().map(|d| &d.summary);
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
                .note
                .doc
                .as_ref()
                .is_some_and(|d| d.summary.id == id && d.dirty)
                || b.note.saving.is_some();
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
        let Some(d) = &mut self.places.books.note.doc else {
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

    pub(super) fn empty_note(&self, cx: &Context<Self>) -> AnyElement {
        let b = &self.places.books;
        if b.opening.is_some() || b.listing.is_some() || b.note.error.is_some() {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_marked_where_they_begin() {
        assert_eq!(
            found_at("Fly to Lisbon, lisp", "lis FL"),
            [0..2, 7..10, 15..18]
        );
        assert_eq!(found_at("A list", "ist").len(), 0);
        assert_eq!(found_at("Straße, a", "straße a"), [0..7, 9..10]);
        assert_eq!(found_at("Straße", "").len(), 0);
    }
}
