//! The person's notes, found, read and written here. It is the note the
//! windows have, with its own way to write and to keep itself; the launcher
//! only gives it room.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::future::{BoxFuture, FutureExt as _, Shared};
use gpui::{
    Context, Focusable as _, Keystroke, Pixels, RenderImage, ScrollStrategy, SharedString, Task,
    UniformListScrollHandle, Window,
};
use zephium_core::notes::{NoteCall, NoteQuery, NoteResponse, NoteSummary};
use zephium_core::product::{CardId, Error, ProfileId, ResourceId, WorkspaceId};
use zephium_core::tasks::Date;
use zephium_find::{Found, Named, Sources, Thing, What};
use zephium_host::product::Book;
use zephium_ui::parts::inline::Rope;
use zephium_ui::parts::Lead;
use zephium_ui::tokens::space;

use super::{At, Deed, Kept, Launcher, Was};
use crate::shell::places::books::{
    piece, said, Desk, Draws as _, Keeps as _, Known, Note, Offer, Written,
};
use crate::shell::places::TaskState;

/// Whoever comes back so soon goes on where they wrote.
const SOON: Duration = Duration::from_secs(2 * 60);
/// So long the note is offered before anything is typed.
const LATELY: Duration = Duration::from_secs(8 * 60 * 60);
/// Notes whose days are read. The older ones are found all the same.
const DATED: u16 = 200;
/// Notes that only have the words somewhere in them.
const INSIDE: u16 = 30;
/// Pages a note speaks of whose names are looked up.
const PAGES: usize = 40;

/// The list is about the notes.
struct Level {
    /// What led there.
    was: Option<Was>,
    /// The note has all the room, and the caret.
    wide: bool,
    /// One came straight to the note, so there is no list to go back to.
    alone: bool,
    /// It was opened to begin this one.
    new: bool,
    /// What was typed in the list, for when one comes back to it.
    words: String,
}

#[derive(Default)]
pub(super) struct Notes {
    level: Option<Level>,
    pub note: Note,
    /// Every note, by what it is called.
    all: Arc<Named>,
    known: HashMap<ResourceId, NoteSummary>,
    /// The notes that have these words somewhere in them.
    inside: (String, Vec<Found>),
    reads: Option<Task<()>>,
    looks: Option<Task<()>>,
    opening: Option<Task<()>>,
    /// The open note was written in since it was opened here.
    wrote: bool,
    /// The pages it speaks of, and which note that is.
    pages: Vec<Page>,
    pages_of: Option<String>,
    pub list: UniformListScrollHandle,
}

struct Page {
    card: Option<CardId>,
    found: Found,
    icon: Option<Arc<RenderImage>>,
}

/// The note one wrote in last, for when the launcher comes again.
pub(super) struct Left {
    whose: Option<ProfileId>,
    note: Note,
    /// The caret was in it when the launcher went.
    writing: bool,
    since: Instant,
    /// Its last words, on their way.
    kept: Option<Shared<Keeping>>,
}

type Keeping = BoxFuture<'static, Option<NoteSummary>>;

/// Words on their way to their file that nobody looks at any more.
pub(super) struct Owed {
    kept: Shared<Keeping>,
    body: Rope,
}

impl Notes {
    pub fn is_open(&self) -> bool {
        self.level.is_some()
    }

    /// The note has all the room.
    pub fn is_wide(&self) -> bool {
        self.level.as_ref().is_some_and(|level| level.wide)
    }

    pub fn is_new(&self) -> bool {
        self.level
            .as_ref()
            .is_some_and(|level| level.wide && level.new)
    }

    pub fn is_new_now(&mut self) {
        if let Some(level) = &mut self.level {
            level.new = true;
        }
    }

    /// There is a list behind the note.
    pub fn is_found(&self) -> bool {
        self.level.as_ref().is_some_and(|level| !level.alone)
    }

    pub fn when(&self, id: ResourceId) -> Option<i64> {
        self.known.get(&id)?.modified_at.parse().ok()
    }

    /// Takes the level away and gives what led there.
    pub fn end(&mut self) -> Option<Was> {
        self.looks = None;
        self.opening = None;
        self.level.take()?.was
    }
}

impl super::Computer {
    /// What was written and isn't kept yet; whoever quits waits for it. What
    /// couldn't be kept comes back as it was written.
    pub(super) fn owed(&self) -> Vec<BoxFuture<'static, Option<Rope>>> {
        let owed = std::mem::take(&mut *self.owed.borrow_mut());
        owed.into_iter()
            .map(|one| async move { one.kept.await.is_none().then_some(one.body) }.boxed())
            .collect()
    }
}

/// Keys that mean something in a note, held with the system's own key.
fn in_note(stroke: &Keystroke) -> bool {
    let (shift, alt) = (stroke.modifiers.shift, stroke.modifiers.alt);
    match stroke.key.as_str() {
        "a" | "b" | "c" | "e" | "i" | "k" | "v" | "x" | "y" | "z" | "`" => true,
        "backspace" | "delete" | "enter" | "home" | "end" | "left" | "right" | "up" | "down" => {
            true
        }
        "l" | "u" | "7" | "8" | "&" | "*" => shift,
        "0" | "1" | "2" | "3" => alt,
        _ => false,
    }
}

impl Launcher {
    /// Notes and tasks are the person's own, and nothing private gets there.
    pub(super) fn may_keep(&mut self, cx: &mut Context<Self>) -> bool {
        let may = !self.around.private();
        if !may {
            self.say("Notes and tasks need a regular window.", cx);
        }
        may
    }

    /// The list is about the notes now.
    pub(super) fn open_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_keep(cx) {
            return;
        }
        let was = self.up_from_here(cx);
        self.notes.level = Some(Level {
            was: Some(was),
            wide: false,
            alone: false,
            new: false,
            words: String::new(),
        });
        self.read_notes(cx);
        self.write("", window, cx);
        self.answer(cx);
    }

    /// A new note, begun with these words, and the caret in it.
    pub(super) fn begin_note(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_keep(cx) {
            return;
        }
        self.make_room(window, cx);
        self.notes.note.begin(words);
        self.save_note(cx);
        self.write_note(window, cx);
    }

    /// The same with all of this in it.
    pub(super) fn begin_with(&mut self, body: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_keep(cx) {
            return;
        }
        self.make_room(window, cx);
        self.notes.note.begin_with(&body);
        self.save_note(cx);
        self.write_note(window, cx);
    }

    /// Opens a note right here, the caret where one wrote in it last.
    pub(super) fn open_note(
        &mut self,
        id: ResourceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.may_keep(cx) {
            return;
        }
        if self.notes.is_open() && self.notes.note.id() == Some(id) {
            return self.write_note(window, cx);
        }
        self.make_room(window, cx);
        let ours = |left: &mut Left| left.note.id().unwrap_or_else(unkept) == id;
        let left = self.computer.left.borrow_mut().take_if(ours);
        if let Some(left) = left {
            self.take_up(left, window, cx);
            return self.write_note(window, cx);
        }
        let record = self.around.book(get(id));
        self.notes.opening = Some(cx.spawn_in(window, async move |this, cx| {
            let record = record.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.notes.opening = None;
                match record {
                    Ok(NoteResponse::Record { record }) if !record.summary.trashed => {
                        this.notes.note.open(record);
                        this.write_note(window, cx);
                    }
                    _ => {
                        this.leave_note(window, cx);
                        this.say("This note couldn’t be opened.", cx);
                    }
                }
            });
        }));
        cx.notify();
    }

    /// Makes room for a note: the one that was there is put away, and from
    /// anywhere but the list one comes back to where one was.
    fn make_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_away(false, cx);
        if self.notes.level.is_none() {
            let was = self.up_from_here(cx);
            self.notes.level = Some(Level {
                was: Some(was),
                wide: false,
                alone: true,
                new: false,
                words: String::new(),
            });
        }
        if let Some(level) = &mut self.notes.level {
            level.new = false;
        }
        self.widen(window, cx);
    }

    /// The note has all the room. The line above it is free for finding
    /// another one.
    fn widen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(level) = self.notes.level.as_mut().filter(|level| !level.wide) {
            level.wide = true;
            level.words = std::mem::take(&mut self.typed);
            self.write("", window, cx);
        }
    }

    /// The note gets the caret and all the room.
    fn write_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.widen(window, cx);
        self.rests = None;
        self.said = None;
        self.know_pages(cx);
        self.notes.wrote = true;
        if self.notes.note.is_untouched() {
            // Who opens one goes on where it ends.
            self.write_on(window, cx);
        } else {
            self.go_on_at_caret(window, cx);
        }
        cx.notify();
    }

    /// Out of the note: to the list it was found in, or to where one was.
    pub(super) fn leave_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.notes.opening = None;
        let Some(level) = &mut self.notes.level else {
            return;
        };
        self.input.update(cx, |input, cx| input.focus(window, cx));
        if level.alone {
            return self.leave_notes(window, cx);
        }
        level.wide = false;
        let words = std::mem::take(&mut level.words);
        self.write(&words, window, cx);
        // It stands where it stood, or where it is now that it is there.
        let id = self.notes.note.id();
        self.list_notes();
        let same = |row: &Found| id.is_some_and(|id| row.what == What::Note(id));
        if let Some(at) = self.rows.iter().position(same) {
            self.at = At::Row(at);
            self.scroll_in_notes();
        }
        self.notes.note.put_down(cx);
        // One that was only begun leaves nothing behind.
        if self.notes.note.name().is_none() {
            self.put_away(false, cx);
        }
        self.know_again(cx);
        cx.notify();
    }

    pub(super) fn leave_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_away(false, cx);
        self.know_again(cx);
        if let Some(was) = self.notes.end() {
            self.be_again(was, window, cx);
        }
    }

    /// The list of all of them, from a note that was opened by itself too.
    pub(super) fn find_another(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(level) = &mut self.notes.level else {
            return;
        };
        level.alone = false;
        self.leave_note(window, cx);
        self.read_notes(cx);
        self.write("", window, cx);
        self.answer(cx);
    }

    /// Words were typed in the line above the note: it is about the list then.
    pub(super) fn typed_over_note(&mut self, cx: &mut Context<Self>) {
        let Some(level) = self.notes.level.as_mut().filter(|level| level.wide) else {
            return;
        };
        level.words.clear();
        (level.wide, level.alone) = (false, false);
        self.notes.note.put_down(cx);
        self.read_notes(cx);
    }

    /// The note leaves the room and is kept. One that was written in is there
    /// to go on with.
    pub(super) fn put_away(&mut self, writing: bool, cx: &mut Context<Self>) {
        self.notes.wrote |= self.notes.note.is_written_in();
        self.notes.note.put_down(cx);
        let mut note = std::mem::take(&mut self.notes.note);
        self.notes.pages_of = None;
        let wrote = std::mem::take(&mut self.notes.wrote);
        if note.name().is_none() && note.id().is_none() {
            return;
        }
        let kept = note.finish().map(|left| {
            let body = left.body.clone();
            let kept = self.around.keep_note(left).shared();
            self.computer.owed.borrow_mut().push(Owed {
                kept: kept.clone(),
                body,
            });
            // It is kept as well when the launcher is gone before.
            let (computer, done) = (self.computer.clone(), kept.clone());
            cx.spawn(async move |_, cx| {
                if let Some(note) = done.clone().await {
                    cx.update(|cx| cx.set_global(Written(note)));
                    let mut owed = computer.owed.borrow_mut();
                    owed.retain(|one| !one.kept.ptr_eq(&done));
                }
            })
            .detach();
            kept
        });
        if wrote {
            self.computer.left.replace(Some(Left {
                whose: self.around.whose(),
                note,
                writing,
                since: cx.background_executor().now(),
                kept,
            }));
        }
    }

    /// Goes on with a note that was put away, and looks whether somebody
    /// changed it since.
    fn take_up(&mut self, left: Left, window: &mut Window, cx: &mut Context<Self>) {
        self.notes.note = left.note;
        let id = self.notes.note.id();
        if let Some(kept) = left.kept.clone() {
            // What comes of it is seen here again.
            let mut owed = self.computer.owed.borrow_mut();
            owed.retain(|one| !one.kept.ptr_eq(&kept));
            drop(owed);
            let answer = async move {
                let summary = kept.await.ok_or(Error::Missing)?;
                Ok(NoteResponse::Applied {
                    request_id: String::new(),
                    summary,
                })
            };
            self.wait_for(answer.boxed().shared(), id.is_none(), cx);
        }
        if let Some(id) = id {
            self.read_anew(id, left.kept, window, cx);
        }
    }

    /// The note was written in somewhere else.
    pub(super) fn note_written(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let note = &cx.global::<Written>().0;
        let older = self.notes.note.is_older(note) && !self.notes.note.owes();
        if let Some(id) = ResourceId::parse(&note.id).filter(|_| older) {
            self.read_anew(id, None, window, cx);
        }
    }

    fn read_anew(
        &mut self,
        id: ResourceId,
        after: Option<Shared<BoxFuture<'static, Option<NoteSummary>>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let around = self.around.clone();
        self.notes.opening = Some(cx.spawn_in(window, async move |this, cx| {
            if let Some(kept) = after {
                kept.await;
            }
            let Ok(NoteResponse::Record { record }) = around.book(get(id)).await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if this.notes.note.renew(record, cx) {
                    if this.notes.is_wide() {
                        this.go_on_at_caret(window, cx);
                    }
                    cx.notify();
                }
            });
        }));
    }

    /// Whoever was writing just now goes on where they were.
    pub(super) fn go_on_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.around.private() {
            return;
        }
        let (whose, now) = (self.around.whose(), cx.background_executor().now());
        let soon =
            |left: &mut Left| left.writing && left.whose == whose && now - left.since <= SOON;
        let left = self.computer.left.borrow_mut().take_if(soon);
        if let Some(left) = left {
            self.make_room(window, cx);
            self.take_up(left, window, cx);
            self.write_note(window, cx);
        }
    }

    /// The note to go on with, before anything is typed.
    pub(super) fn note_to_go_on(&self, cx: &Context<Self>) -> Option<Found> {
        let (whose, now) = (self.around.whose(), cx.background_executor().now());
        let left = self.computer.left.borrow();
        let left = left.as_ref().filter(|_| !self.around.private())?;
        if left.whose != whose || now - left.since > LATELY {
            return None;
        }
        let id = left.note.id().unwrap_or_else(unkept);
        let thing = Thing::new(What::Note(id), left.note.name()?, 0.);
        Some(Found::from(&thing.detail("Go on writing")))
    }

    /// Opens it large, in the window. What was just written comes first.
    pub(super) fn open_large(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.notes.note.name().is_none() {
            return;
        }
        let id = self.notes.note.id();
        self.notes.wrote = true;
        self.put_away(false, cx);
        let left = self.computer.left.borrow();
        let kept = left.as_ref().and_then(|left| left.kept.clone());
        drop(left);
        self.notes.opening = Some(cx.spawn_in(window, async move |this, cx| {
            let kept = match kept {
                Some(kept) => kept.await,
                None => None,
            };
            let id = kept.and_then(|note| ResourceId::parse(&note.id)).or(id);
            let _ = this.update_in(cx, |this, window, cx| match id {
                Some(id) => this.deed(Deed::Go(What::Note(id)), window, cx),
                None => this.say("The note couldn’t be kept.", cx),
            });
        }));
    }

    /// All the notes as they are known, and then their days.
    fn read_notes(&mut self, cx: &mut Context<Self>) {
        self.know_notes();
        let read = self.around.book(list(String::new(), DATED));
        self.notes.reads = Some(cx.spawn(async move |this, cx| {
            let Ok(NoteResponse::Page { items, .. }) = read.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let known = items.into_iter();
                let known = known.filter_map(|note| Some((ResourceId::parse(&note.id)?, note)));
                this.notes.known.extend(known);
                cx.notify();
            });
        }));
    }

    fn know_notes(&mut self) {
        let mind = self.around.mind();
        let notes = mind.named.0.iter();
        let notes = notes.filter(|thing| matches!(thing.what, What::Note(_)));
        self.notes.all = Arc::new(Named(notes.cloned().collect()));
    }

    /// They were read again while the list is there: the chosen one stays the
    /// chosen one.
    pub(super) fn notes_came(&mut self, cx: &mut Context<Self>) {
        let was = self.notes.all.clone();
        self.know_notes();
        if was == self.notes.all || self.with.is_some() || self.notes.is_wide() {
            return;
        }
        let chosen = self.chosen().map(|row| row.what.clone());
        self.list_notes();
        let same = |row: &Found| Some(&row.what) == chosen.as_ref();
        self.at = At::Row(self.rows.iter().position(same).unwrap_or_default());
        self.scroll_in_notes();
        self.read_beside(cx);
        cx.notify();
    }

    /// The rows for the words as they are.
    pub(super) fn find_notes(&mut self, cx: &mut Context<Self>) {
        self.phrases.clear();
        self.web = None;
        self.list_notes();
        self.at = At::Row(0);
        self.by_keys = true;
        self.notes.list.scroll_to_item(0, ScrollStrategy::Top);
        self.notes.looks = None;
        if self.typed.trim().is_empty() {
            self.rests = None;
            return self.read_beside(cx);
        }
        self.rests = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(super::find::RESTS).await;
            let _ = this.update(cx, |this, cx| {
                this.rests = None;
                this.look_inside(cx);
                this.read_beside(cx);
                cx.notify();
            });
        }));
    }

    fn list_notes(&mut self) {
        let words = self.typed.trim().to_owned();
        let all = self.notes.all.clone();
        let mut rows: Vec<Found> = if words.is_empty() {
            all.0.iter().map(Found::from).collect()
        } else {
            self.sources(|s| {
                let notes = Sources {
                    memory: None,
                    named: &[&all],
                    ..*s
                };
                notes.own(&words, all.0.len())
            })
        };
        if !words.is_empty() {
            if self.notes.inside.0 == words {
                let more = self.notes.inside.1.iter();
                let more = more.filter(|one| rows.iter().all(|row| row.what != one.what));
                let more: Vec<_> = more.cloned().collect();
                rows.extend(more);
            }
            let new = Thing::new(What::NewNote(words.clone()), words, 0.);
            rows.push(Found::from(&new));
        }
        for row in &mut rows {
            if matches!(row.what, What::Note(_)) {
                row.name = said(&row.name, &row.detail).0.to_owned();
            }
        }
        self.rows = rows;
        self.under.clear();
        self.under_of = None;
    }

    /// Looks for the words in what the notes say, below those called so.
    fn look_inside(&mut self, cx: &mut Context<Self>) {
        let words = self.typed.trim().to_owned();
        let read = self.around.book(list(words.clone(), INSIDE));
        self.notes.looks = Some(cx.spawn(async move |this, cx| {
            let Ok(NoteResponse::Page { items, .. }) = read.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.typed.trim() != words || !this.notes.is_open() || this.with.is_some() {
                    return;
                }
                let mut found = Vec::with_capacity(items.len());
                for note in items {
                    let Some(id) = ResourceId::parse(&note.id) else {
                        continue;
                    };
                    let thing = Thing::new(What::Note(id), note.title.clone(), 0.);
                    found.push(Found::from(&thing.detail(note.preview.clone())));
                    this.notes.known.insert(id, note);
                }
                this.notes.inside = (words, found);
                let chosen = this.chosen().map(|row| row.what.clone());
                let first = this.at == At::Row(0);
                this.list_notes();
                // Nothing moves under the finger: who went to a row stays on it.
                if !first {
                    let same = |row: &Found| Some(&row.what) == chosen.as_ref();
                    this.at = At::Row(this.rows.iter().position(same).unwrap_or_default());
                }
                this.read_beside(cx);
                cx.notify();
            });
        }));
    }

    /// The chosen note is read beside the list.
    pub(super) fn read_beside(&mut self, cx: &mut Context<Self>) {
        if !self.notes.is_open() || self.notes.is_wide() || self.with.is_some() {
            return;
        }
        let id = match self.chosen().map(|found| &found.what) {
            Some(What::Note(id)) => *id,
            _ => {
                self.notes.opening = None;
                return self.put_away(false, cx);
            }
        };
        if self.notes.note.id() == Some(id) {
            self.notes.opening = None;
            return;
        }
        let record = self.around.book(get(id));
        self.notes.opening = Some(cx.spawn(async move |this, cx| {
            let Ok(NoteResponse::Record { record }) = record.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.put_away(false, cx);
                this.notes.note.open(record);
                cx.notify();
            });
        }));
    }

    pub(super) fn scroll_in_notes(&self) {
        if let At::Row(at) = self.at {
            self.notes.list.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    /// Keys while the list is about notes, or one is written in. Nothing where
    /// they mean what they mean everywhere.
    pub(super) fn key_note(
        &mut self,
        key: &str,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let keys = &stroke.modifiers;
        let ours = keys.secondary(cx);
        let in_line = self.input.focus_handle(cx).is_focused(window);
        if self.notes.note.is_written_in() && !in_line {
            if !ours && self.notes.note.is_composing(cx) {
                return Some(false);
            }
            match key {
                "escape" => {
                    if !self.leave_link(window, cx) {
                        self.leave_note(window, cx);
                    }
                }
                _ if !ours || in_note(stroke) => return Some(false),
                "w" => self.close(cx),
                "o" => self.open_large(window, cx),
                "f" => self.find_another(window, cx),
                "n" => self.begin_note("", window, cx),
                // The keys of a window aren't meant for the app below.
                _ => {}
            }
            return Some(true);
        }
        let empty = self.typed.is_empty();
        if self.notes.is_wide() {
            match key {
                "escape" => self.leave_note(window, cx),
                "backspace" if empty => self.leave_note(window, cx),
                "enter" | "down" | "tab" => self.write_note(window, cx),
                "o" if ours => self.open_large(window, cx),
                "f" if ours => self.find_another(window, cx),
                "n" if ours => self.begin_note("", window, cx),
                "w" if ours => self.close(cx),
                _ if ours && !in_note(stroke) => {}
                _ => return Some(false),
            }
            return Some(true);
        }
        match key {
            "escape" | "backspace" if empty => self.leave_notes(window, cx),
            "right" if empty && !keys.modified() => match self.chosen().map(|found| &found.what) {
                Some(What::Note(id)) => self.open_note(*id, window, cx),
                _ => return None,
            },
            "n" if ours => {
                let words = self.typed.trim().to_owned();
                self.begin_note(&words, window, cx);
            }
            "f" if ours => {}
            _ => return None,
        }
        Some(true)
    }

    /// What the note speaks of, for it to be drawn with. It is looked up when
    /// the note is opened, not for every letter.
    pub(super) fn know_pages(&mut self, cx: &mut Context<Self>) {
        let of = self.notes.note.summary().map(|note| note.id.clone());
        if self.notes.pages_of != of {
            self.notes.pages_of = of;
            let mut seen = std::collections::HashSet::new();
            let links = self.notes.note.links();
            let links = links.into_iter().filter(|link| seen.insert(link.clone()));
            let page = |link: String| {
                let (card, found) = match link.strip_prefix("page:") {
                    Some(id) => {
                        let id = CardId::parse(id)?;
                        (Some(id), self.around.page(id, cx)?)
                    }
                    None => (None, self.sources(|s| s.place(&link))?),
                };
                Some(Page {
                    card,
                    found,
                    icon: None,
                })
            };
            let pages = links.take(PAGES).filter_map(page).collect();
            self.notes.pages = pages;
        }
        for i in 0..self.notes.pages.len() {
            let page = &self.notes.pages[i];
            if page.icon.is_none()
                && let Some(url) = page.found.url.clone()
            {
                self.notes.pages[i].icon = self.site_mark(&url, cx);
            }
        }
    }

    fn page_of(&self, url: &str, card: Option<CardId>) -> Option<&Page> {
        self.notes.pages.iter().find(|page| {
            card.is_some() && page.card == card || page.found.url.as_deref() == Some(url)
        })
    }
}

/// Stands for a note that has no file yet.
fn unkept() -> ResourceId {
    0_u128.into()
}

fn get(id: ResourceId) -> Book {
    Book::Call(NoteCall::Get { id: id.to_string() })
}

fn list(search: String, limit: u16) -> Book {
    Book::Call(NoteCall::List {
        query: NoteQuery {
            search,
            trashed: false,
            after: None,
            limit,
        },
    })
}

impl Desk for Launcher {
    fn note(&self) -> &Note {
        &self.notes.note
    }
    fn note_mut(&mut self) -> &mut Note {
        &mut self.notes.note
    }
    fn book(&self, call: Book) -> Kept {
        self.around.book(call)
    }
    fn saved(&mut self, note: NoteSummary, _: bool, _: &mut Context<Self>) {
        self.stale = true;
        if let Some(id) = ResourceId::parse(&note.id) {
            // It is the same note, and has its number now.
            self.notes.pages_of = Some(note.id.clone());
            self.notes.known.insert(id, note);
        }
    }
    fn try_again(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.read_notes(cx);
    }
    fn say(&mut self, words: &'static str, cx: &mut Context<Self>) {
        self.said = Some((false, words.into()));
        cx.notify();
    }
    /// The room itself is pressed to write on, see [`Launcher::leaf`].
    fn room_below(&self) -> Pixels {
        space::s16()
    }
    fn still(&self) -> bool {
        self.still
    }
    fn day(&self) -> Date {
        super::today()
    }
    fn room(&self) -> Option<WorkspaceId> {
        None
    }
    fn page_name(&self, url: &str) -> Option<SharedString> {
        let name = &self.page_of(url, None)?.found.name;
        (!name.is_empty()).then(|| name.clone().into())
    }
    fn page_url(&self, card: CardId) -> Option<String> {
        self.page_of("", Some(card))?.found.url.clone()
    }
    fn page_at(&self, url: &str) -> Option<CardId> {
        self.page_of(url, None)?.card
    }
    fn known(&self, url: &str, card: Option<CardId>) -> Known {
        let page = self.page_of(url, card);
        Known {
            title: self.page_name(url),
            icon: page.and_then(|page| page.icon.clone()),
            ..Known::default()
        }
    }
    fn lead(&self, url: &str, name: &str) -> Lead {
        match self.known(url, None).icon {
            Some(icon) => Lead::Picture(icon),
            None => {
                let site = crate::media::site(url);
                Lead::Letter(site.unwrap_or_else(|| name.to_owned()).into())
            }
        }
    }
    fn picture(&self, _: CardId) -> Option<Arc<RenderImage>> {
        None
    }
    fn task(&self, id: ResourceId) -> Option<TaskState> {
        Some(self.state_of(id))
    }
    fn tick(&mut self, id: ResourceId, done: bool, cx: &mut Context<Self>) {
        self.tick_task(id, !done, cx);
    }
    fn add_task(
        &mut self,
        task: zephium_core::product::Task,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
    ) {
        let kept = self.around.add_task(task, cx);
        cx.spawn(async move |this, cx| {
            let kept = kept.await;
            let _ = this.update(cx, |this, cx| {
                this.stale = true;
                then(this, kept, cx);
            });
        })
        .detach();
    }
    fn follow(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        let what = match target.split_once(':') {
            Some(("note", id)) => {
                if let Some(id) = ResourceId::parse(id) {
                    self.open_note(id, window, cx);
                }
                return;
            }
            Some(("workspace", id)) => WorkspaceId::parse(id).map(What::Workspace),
            Some(("task", id)) => ResourceId::parse(id).map(What::Task),
            Some(("page", id)) => {
                let page = CardId::parse(id).and_then(|id| self.page_of("", Some(id)));
                page.map(|page| page.found.what.clone())
            }
            Some(("http" | "https", _)) if zephium_core::product::valid_url(target) => {
                Some(What::Page(target.to_owned()))
            }
            _ => None,
        };
        if let Some(what) = what {
            self.deed(Deed::Go(what), window, cx);
        }
    }
    fn pieces(&self) -> Vec<Offer> {
        let mind = self.around.mind();
        let named = |kind: &'static str, id: fn(&What) -> Option<String>| {
            let things = mind.named.0.iter();
            let things = things.filter_map(move |thing| Some((thing, id(&thing.what)?)));
            things
                .take(4)
                .map(move |(thing, id)| piece(&thing.name, kind, &id))
        };
        let notes = named("note", |what| match what {
            What::Note(id) => Some(id.to_string()),
            _ => None,
        });
        let tasks = named("task", |what| match what {
            What::Task(id) => Some(id.to_string()),
            _ => None,
        });
        let rooms = named("workspace", |what| match what {
            What::Workspace(id) => Some(id.to_string()),
            _ => None,
        });
        notes.chain(tasks).chain(rooms).collect()
    }
}
