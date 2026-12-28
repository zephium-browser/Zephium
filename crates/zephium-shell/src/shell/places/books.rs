//! A document is a persistent rope. Only its active paragraph owns an input.
use super::hands::At;
use super::{Panel, Shell};
use crate::model::{Ask, ResourceId};
use futures_util::future::{BoxFuture, FutureExt as _, Shared};
use gpui::{AppContext as _, Context, Entity, ListAlignment, ListState, Window};
use zephium_core::{
    notes::{
        NoteCall as Call, NoteQuery, NoteRecord, NoteResponse as Reply, NoteSummary, MAX_NOTE_BYTES,
    },
    product as p,
};
use zephium_host::product::{words, Book};
use zephium_ui::parts::inline::{InputEvent, TextareaState};
use zephium_ui::parts::inline::{Rope, RopeExt};

mod blank;
mod commands;
mod draw;
mod list;
mod write;

#[derive(Default)]
pub(super) struct Books {
    items: Vec<NoteSummary>,
    trash: bool,
    mentions: Option<String>,
    conflict: Option<NoteRecord>,
    copy: bool,
    pub(super) watching: Option<gpui::Task<()>>,
    next: Option<String>,
    search: String,
    loaded: bool,
    menu: bool,
    /// There is room for the list or for a note, not for both.
    narrow: bool,
    pub(super) from: Option<zephium_canvas::model::Rect>,
    /// The note that gets a folder of its own.
    folder: Option<String>,
    before_folder: Option<super::Line>,
    doc: Option<Document>,
    listing: Option<gpui::Task<()>>,
    opening: Option<gpui::Task<()>>,
    saving: Option<gpui::Task<()>>,
    receipt: Option<Shared<BoxFuture<'static, Result<Reply, p::Error>>>>,
    clip: Option<gpui::Task<()>>,
    action: Option<gpui::Task<()>>,
    error: Option<&'static str>,
}

impl Books {
    pub(super) fn end_folder(&mut self, line: &mut Option<super::Line>) {
        if self.folder.take().is_some() {
            *line = self.before_folder.take();
        }
    }

    /// Notes come into sight, or go out of it.
    pub(super) fn turn(&mut self, seen: bool) {
        self.listing = None;
        self.loaded &= !seen;
        if !seen {
            self.watching = None;
        }
    }

    pub(super) fn list_first(&mut self, first: bool) {
        self.menu = first;
    }

    /// Whether its list is what stands in a narrow room.
    pub(super) fn lists(&self) -> bool {
        self.menu || self.doc.is_none()
    }
}

struct Picture {
    image: Option<std::sync::Arc<gpui::RenderImage>>,
    _task: gpui::Task<()>,
}
// Lines that aren't written in keep their words while a neighbour is.
struct Prose {
    source: gpui::SharedString,
    words: std::rc::Rc<words::Words>,
}
struct Document {
    prose: std::collections::BTreeMap<usize, Prose>,
    fences: Vec<usize>,
    summary: NoteSummary,
    body: Rope,
    choice: usize,
    choices: gpui::ScrollHandle,
    redo: Vec<write::Step>,
    undo: Vec<write::Step>,
    group: Option<std::time::Instant>,
    row: usize,
    growing: bool,
    checked: Option<usize>,
    input: Option<(Entity<TextareaState>, [gpui::Subscription; 2])>,
    writing: write::Line,
    /// Where the caret stood before the change that comes.
    caret: usize,
    /// Where a selection over several lines began. It ends at the caret.
    anchor: Option<write::Spot>,
    /// Where the pointer went down, and whether that line was written in.
    press: Option<(write::Spot, bool)>,
    /// The address of the marked words, while one writes it.
    linking: Option<(
        Entity<zephium_ui::parts::inline::InputState>,
        std::ops::Range<usize>,
        gpui::Subscription,
    )>,
    /// Where the words of each line stand on the screen.
    places: std::rc::Rc<std::cell::RefCell<std::collections::BTreeMap<usize, gpui::TextLayout>>>,
    list: ListState,
    dirty: bool,
    images: std::collections::BTreeMap<usize, Picture>,
}
impl Document {
    fn new(record: NoteRecord) -> Self {
        let body = Rope::from_str(&record.markdown);
        let list = ListState::new(body.lines_len(), ListAlignment::Top, Default::default());
        Self {
            prose: Default::default(),
            fences: record
                .markdown
                .lines()
                .enumerate()
                .filter_map(|(i, s)| words::fence(s).then_some(i))
                .collect(),
            summary: record.summary,
            body,
            list,
            row: 0,
            growing: false,
            checked: None,
            images: Default::default(),
            writing: Default::default(),
            caret: 0,
            anchor: None,
            press: None,
            linking: None,
            places: Default::default(),
            input: None,
            choice: 0,
            choices: Default::default(),
            redo: vec![],
            undo: vec![],
            group: None,
            dirty: false,
        }
    }
    // Undo swaps the whole rope. Ordinary edits only revisit the affected lines.
    fn restore_fences(&mut self) {
        self.fences.clear();
        let mut row = 0;
        let mut prefix = 0;
        let mut maybe = vec![];
        for byte in self.body.chunks().flat_map(str::bytes) {
            if byte == b'\n' {
                row += 1;
                prefix = 0
            } else if byte == b'`' && prefix < 3 {
                prefix += 1;
                if prefix == 3 {
                    maybe.push(row)
                }
            } else {
                prefix = 3
            }
        }
        maybe.retain(|&row| self.fenced(row));
        self.fences = maybe;
    }
    fn fenced(&self, row: usize) -> bool {
        let line = self.body.slice_line(row);
        let start = line.chunks().flat_map(str::bytes).take(3);
        start.eq(b"```".iter().copied()) && words::fence(&line.to_string())
    }
    fn in_code(&self, row: usize) -> bool {
        self.fences.partition_point(|&i| i < row) % 2 == 1
    }
    fn change(&mut self, range: std::ops::Range<usize>, value: &str, typing: bool) -> bool {
        if self.body.len() - range.len() + value.len() > MAX_NOTE_BYTES || value.contains('\0') {
            return false;
        }
        let now = std::time::Instant::now();
        if !typing
            || self
                .group
                .is_none_or(|last| now.duration_since(last) > std::time::Duration::from_secs(1))
        {
            if self.undo.len() == 64 {
                self.undo.remove(0);
            }
            let now = self.now(self.caret);
            self.undo.push(now);
        }
        self.redo.clear();
        self.choice = 0;
        self.group = typing.then_some(now);
        self.put(range, value);
        true
    }
    fn now(&self, at: usize) -> write::Step {
        write::Step {
            body: self.body.clone(),
            row: self.row,
            cell: self.writing.cell.unwrap_or(0),
            at,
        }
    }
    /// Changes the text as a part of the step before.
    fn put(&mut self, range: std::ops::Range<usize>, value: &str) {
        let n = self.body.lines_len();
        let edited = self.body.offset_to_point(range.start).row;
        self.images.retain(|i, _| *i < edited);
        self.body.remove(range.clone());
        self.body.insert(range.start, value);
        let count = self.body.lines_len();
        if count != n || value.starts_with("```") || !self.fences.is_empty() {
            let last = edited + value.matches('\n').count();
            let old_last = last + n - count;
            let from = self.fences.partition_point(|&i| i < edited);
            let until = self.fences.partition_point(|&i| i <= old_last);
            if count != n {
                for i in &mut self.fences[until..] {
                    *i = *i + count - n;
                }
            }
            let fences: Vec<_> = (edited..=last).filter(|&i| self.fenced(i)).collect();
            self.fences.splice(from..until, fences);
        }
        if count != n || value.contains('\n') {
            self.prose.retain(|i, _| *i < edited);
        } else {
            self.prose.remove(&edited);
        }
        if count != n {
            self.places.borrow_mut().retain(|i, _| *i < edited);
            self.list.splice(
                edited..edited + 1 + n.saturating_sub(count),
                1 + count.saturating_sub(n),
            );
        }
        self.dirty = true;
    }
    /// One step back or forth. Gives where one wrote then.
    fn step(&mut self, back: bool, at: usize) -> Option<(usize, usize, usize)> {
        let steps = if back { &mut self.undo } else { &mut self.redo };
        let to = steps.pop()?;
        let now = self.now(at);
        if back {
            self.redo.push(now)
        } else {
            self.undo.push(now)
        }
        self.images.clear();
        self.prose.clear();
        self.places.borrow_mut().clear();
        self.body = to.body;
        self.restore_fences();
        self.list.reset(self.body.lines_len());
        self.row = to.row;
        self.group = None;
        self.dirty = true;
        Some((to.row, to.cell, to.at))
    }
}

fn clean(source: &str) -> String {
    source.replace("\r\n","\n").replace('\r',"\n").chars().filter(|c|matches!(c,'\n'|'\t')||!c.is_control()&&!matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'|'\u{feff}')).collect()
}
#[cfg(test)]
impl Shell {
    pub(in crate::shell) fn write_note(
        &mut self,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.read_note(command(text.into()), w, cx);
    }
}

fn command(text: String) -> Call {
    Call::Create {
        request_id: ResourceId::generate().to_string(),
        markdown: text,
    }
}

async fn load_note(
    weak: &gpui::WeakEntity<Shell>,
    cx: &gpui::AsyncApp,
    scope: p::Scope,
    call: Call,
) -> Result<Reply, p::Error> {
    super::load(weak, cx, scope, |link| {
        let reply = link.book(Book::Call(call.clone()));
        async move {
            match reply.await? {
                Reply::Error {
                    error: zephium_core::notes::NoteError::Unavailable,
                } => Err(p::Error::Unavailable),
                other => Ok(other),
            }
        }
    })
    .await
}

/// What can be put in at the caret: its name, its kind and what is written.
type Offer = (gpui::SharedString, &'static str, String);

impl Shell {
    fn watch_notes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let scope = self.store.scope().0;
        let profile = scope.profile;
        self.places.books.watching = Some(cx.spawn_in(w, async move |weak, cx| {
            let watch = super::load(&weak, cx, scope, |link| {
                let (send, recv) = tokio::sync::oneshot::channel();
                let reply = link.book(Book::Watch(send));
                async move {
                    if !matches!(reply.await?, Reply::Done) {
                        return Err(p::Error::Invalid);
                    }
                    recv.await.map_err(|_| p::Error::Unavailable)
                }
            })
            .await;
            let Ok(mut watch) = watch else {
                let _ = weak.update(cx, |s, cx| {
                    if s.store.scope().0 != scope || !s.in_sight(Panel::Notes) {
                        return;
                    }
                    s.notice(
                        "Couldn’t watch the Notes folder. Reopen Notes to retry.",
                        cx,
                    )
                });
                return;
            };
            while let Some(settle) = watch.wait().await {
                cx.background_executor().timer(settle).await;
                let (change, version) = watch.refresh();
                let Ok(Some(refresh)) = weak.update(cx, |s, _| {
                    (s.store.scope().0.profile == profile).then(|| s.store.link.book(change))
                }) else {
                    break;
                };
                if !matches!(refresh.await, Ok(Reply::Done)) {
                    let _ = weak.update(cx, |s, cx| {
                        s.notice("Couldn’t refresh Notes. Reopen Notes to retry.", cx)
                    });
                    continue;
                }
                if !version.await.is_ok_and(|v| watch.changed(v)) {
                    continue;
                }
                if weak
                    .update_in(cx, |s, w, cx| {
                        if s.store.scope().0.profile != profile || !s.in_sight(Panel::Notes) {
                            return;
                        }
                        let b = &s.places.books;
                        if b.saving.is_none()
                            && b.opening.is_none()
                            && let Some(d) = b.doc.as_ref().filter(|d| !d.dirty)
                        {
                            s.read_note(
                                Call::Get {
                                    id: d.summary.id.clone(),
                                },
                                w,
                                cx,
                            );
                        }
                        s.list_notes(false, w, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
    fn locate_note(&mut self, id: String, cx: &mut Context<Self>) {
        let profile = self.store.scope().0.profile;
        let (send, recv) = tokio::sync::oneshot::channel();
        let reply = self.store.link.book(Book::Locate(id, send));
        self.places.books.action = Some(cx.spawn(async move |weak, cx| {
            let _ = reply.await;
            let path = recv.await;
            let _ = weak.update(cx, |s, cx| {
                if s.store.scope().0.profile == profile {
                    if let Ok(path) = path {
                        cx.reveal_path(&path)
                    } else {
                        s.notice("Couldn’t find this file", cx)
                    }
                }
            });
        }));
    }
    fn list_notes(&mut self, more: bool, w: &mut Window, cx: &mut Context<Self>) {
        let scope = self.store.scope().0;
        let b = &mut self.places.books;
        b.loaded = false;
        let search = b.search.clone();
        let call = if let Some(id) = &b.mentions {
            Call::Backlinks { id: id.clone() }
        } else {
            Call::List {
                query: NoteQuery {
                    search: search.clone(),
                    trashed: b.trash,
                    after: if more { b.next.clone() } else { None },
                    limit: 100,
                },
            }
        };
        b.listing = Some(cx.spawn_in(w, async move |weak, cx| {
            let answer = load_note(&weak, cx, scope, call).await;
            let _ = weak.update_in(cx, |s, w, cx| {
                let b = &mut s.places.books;
                b.listing = None;
                if s.store.scope().0 != scope {
                    return cx.notify();
                }
                b.loaded = true;
                if let Ok(Reply::Page { items, next }) = answer {
                    if more {
                        b.items.extend(items);
                    } else {
                        b.items = items;
                    }
                    b.next = next;
                    if !b.trash
                        && b.mentions.is_none()
                        && b.doc.is_none()
                        && b.opening.is_none()
                        && s.places.open == Some(Panel::Notes)
                        && let Some(note) = s.places.books.items.iter().find(|r| r.editable)
                    {
                        let id = note.id.clone();
                        s.read_note(Call::Get { id }, w, cx);
                    }
                } else {
                    b.error = Some("Couldn’t load notes");
                }
                cx.notify()
            });
        }));
    }
    /// The note the person sees, by its number and title.
    pub(in crate::shell) fn note_in_sight(&self) -> Option<(ResourceId, String)> {
        let books = &self.places.books;
        let doc = books.doc.as_ref().filter(|_| self.in_sight(Panel::Notes))?;
        Some((books.current_note()?, doc.summary.title.clone()))
    }
    pub(crate) fn canvas_note_changed(
        &mut self,
        id: ResourceId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let b = &self.places.books;
        if self.in_sight(Panel::Notes)
            && b.saving.is_none()
            && b.opening.is_none()
            && let Some(d) = b.doc.as_ref().filter(|d| !d.dirty)
            && d.summary.id == id.to_string()
        {
            self.read_note(
                Call::Get {
                    id: d.summary.id.clone(),
                },
                w,
                cx,
            )
        }
    }
    pub(in crate::shell) fn open_notebook(
        &mut self,
        note: ResourceId,
        from: zephium_canvas::model::Rect,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.place == crate::shell::Place::Canvas {
            self.show_panel(Some(Panel::Notes), cx);
            if self.places.open != Some(Panel::Notes) {
                return;
            }
            let grows = !self.reduce() && from.overlaps(self.area().view);
            self.places.books.from = grows.then_some(from);
        } else {
            // What it speaks of stays in view.
            self.bring(Panel::Notes, cx);
            self.places.arriving = None;
        }
        self.read_note(
            Call::Get {
                id: note.to_string(),
            },
            w,
            cx,
        );
    }
    fn read_note(&mut self, call: Call, w: &mut Window, cx: &mut Context<Self>) {
        use gpui::Focusable as _;
        // A note that isn't written yet has no file to read.
        if matches!(&call, Call::Get { id } if id.is_empty()) {
            return;
        }
        let b = &mut self.places.books;
        if b.saving.is_some() || b.doc.as_ref().is_some_and(|d| d.dirty) {
            return self.notice("Save your changes before switching notes", cx);
        }
        b.menu = false;
        let created = match &call {
            Call::Create { markdown, .. } => Some(markdown.clone()),
            _ => None,
        };
        let scope = self.store.scope().0;
        b.opening = Some(cx.spawn_in(w, async move |weak, cx| {
            let answer = load_note(&weak, cx, scope, call).await;
            let _ = weak.update_in(cx, |s, w, cx| {
                let seen = s.in_sight(Panel::Notes);
                // The line goes with the list where there is room for one.
                let line = s.places.hands.notes.line.as_ref();
                let from_line = line.is_some_and(|(l, _)| l.focus_handle(cx).is_focused(w));
                let made = created.is_some();
                let b = &mut s.places.books;
                b.opening = None;
                if s.store.scope().0 != scope {
                    b.loaded = false;
                    return cx.notify();
                }
                if b.doc.as_ref().is_some_and(|d| d.dirty) || b.saving.is_some() {
                    return;
                }
                let record = match answer {
                    Ok(Reply::Record { record }) => record,
                    Ok(Reply::Applied { summary, .. }) => NoteRecord {
                        summary,
                        markdown: created.unwrap_or_default(),
                    },
                    _ => {
                        b.error = Some("Couldn’t open this note");
                        return cx.notify();
                    }
                };
                if record.summary.trashed {
                    if b.doc
                        .as_ref()
                        .is_some_and(|d| d.summary.id == record.summary.id)
                    {
                        b.doc = None;
                    }
                    b.error = Some("This note is in Trash.");
                    cx.notify();
                    return;
                }
                if let Some(d) = &mut b.doc
                    && d.summary.id == record.summary.id
                    && d.summary.revision == record.summary.revision
                {
                    d.summary = record.summary;
                    b.error = None;
                    return cx.notify();
                }
                let empty = record.markdown.is_empty();
                let caret = b
                    .doc
                    .as_ref()
                    .filter(|d| d.summary.id == record.summary.id)
                    .and_then(|d| {
                        d.input
                            .as_ref()
                            .map(|(input, _)| (d.row, input.read(cx).cursor()))
                    })
                    .filter(|_| b.focused_editor(w, cx).is_some());
                b.error = None;
                // To read a note doesn't move it.
                if let Some(old) = b.items.iter_mut().find(|i| i.id == record.summary.id) {
                    *old = record.summary.clone();
                } else if !b.trash && b.mentions.is_none() && b.search.is_empty() {
                    let at = if record.summary.pinned {
                        0
                    } else {
                        b.items.partition_point(|i| i.pinned)
                    };
                    b.items.insert(at, record.summary.clone());
                }
                b.doc = Some(Document::new(record));
                if seen {
                    if let Some((row, at)) = caret
                        && let Some(d) = &b.doc
                    {
                        let row = row.min(d.body.lines_len().saturating_sub(1));
                        s.paragraph(row, at, w, cx)
                    } else if empty {
                        s.paragraph(0, 0, w, cx)
                    } else if made {
                        // Under its name.
                        let rows = s.places.books.doc.as_ref().map(|d| d.body.lines_len());
                        s.paragraph(rows.unwrap_or(1) - 1, usize::MAX, w, cx)
                    } else if from_line && s.places.books.narrow {
                        s.focus_at(At::Notes, w, cx)
                    }
                }
                cx.notify()
            });
        }));
    }

    /// A new note. It becomes a file with its first word, so one that nobody
    /// writes in leaves nothing behind.
    fn blank_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.places.books;
        if b.saving.is_some() || b.doc.as_ref().is_some_and(|d| d.dirty) {
            return self.notice("Save your changes before switching notes", cx);
        }
        b.menu = false;
        b.opening = None;
        b.copy = false;
        b.error = None;
        b.doc = Some(Document::new(NoteRecord {
            summary: NoteSummary {
                id: String::new(),
                revision: String::new(),
                title: String::new(),
                preview: String::new(),
                pinned: false,
                trashed: false,
                editable: true,
                created_at: String::new(),
                modified_at: String::new(),
                path: String::new(),
            },
            markdown: String::new(),
        }));
        self.paragraph(0, 0, w, cx);
    }

    /// If closing overtakes an in-flight save, the newer text has no safe
    /// base revision yet. Preserve it separately instead of guessing one.
    pub(in crate::shell) fn keep_unsent_note(&self) {
        if let Some(d) = self.places.books.doc.as_ref().filter(|d| d.dirty) {
            let body = d.body.clone();
            drop(
                self.store
                    .link
                    .book(Book::Draft(Box::new(move || command(body.to_string())))),
            );
        }
    }

    pub fn finish_note(&mut self) -> Option<BoxFuture<'static, Option<Rope>>> {
        let b = &mut self.places.books;
        let d = b.doc.as_mut()?;
        if !d.dirty && b.receipt.is_none() {
            return None;
        }
        // The quit drain takes over from the frame callback, including on
        // system quit when GPUI no longer runs the normal foreground tasks.
        b.saving.take();
        let receipt = b.receipt.take();
        let dirty = std::mem::take(&mut d.dirty);
        let body = d.body.clone();
        let base = (!b.copy && b.conflict.is_none() && !d.summary.id.is_empty())
            .then(|| d.summary.clone());
        let previous = async move {
            let Some(receipt) = receipt else { return base };
            match receipt.await {
                Ok(Reply::Applied { summary, .. }) => Some(summary),
                _ => None,
            }
        };
        let draft = body.clone();
        let save = self
            .store
            .link
            .finish_note(previous, dirty, move || body.to_string());
        Some(async move { (!save.await).then_some(draft) }.boxed())
    }

    fn save_note(&mut self, cx: &mut Context<Self>) {
        let b = &mut self.places.books;
        if b.saving.is_some() || b.conflict.is_some() {
            return;
        }
        let Some(d) = b.doc.as_mut().filter(|d| d.dirty) else {
            return;
        };
        let body = d.body.clone();
        let id = d.summary.id.clone();
        let base_revision = d.summary.revision.clone();
        let copy = b.copy || id.is_empty();
        let write = self.store.link.book(Book::Draft(Box::new(move || {
            let markdown = body.to_string();
            if copy {
                command(markdown)
            } else {
                Call::Write {
                    request_id: ResourceId::generate().to_string(),
                    id,
                    base_revision,
                    markdown,
                    settle: true,
                }
            }
        })));
        let write = write.boxed().shared();
        b.receipt = Some(write.clone());
        d.dirty = false;
        b.saving = Some(cx.spawn(async move |weak, cx| {
            let answer = write.await;
            let _ = weak.update(cx, |s, cx| {
                let b = &mut s.places.books;
                b.saving = None;
                b.receipt = None;
                let Some(d) = &mut b.doc else { return };
                match answer {
                    Ok(Reply::Applied { summary, .. }) => {
                        b.error = None;
                        b.copy = false;
                        if copy {
                            b.loaded = false;
                        }
                        d.summary = summary.clone();
                        b.items.retain(|r| r.id != summary.id);
                        let at = if summary.pinned {
                            0
                        } else {
                            b.items.partition_point(|i| i.pinned)
                        };
                        if !b.trash && b.mentions.is_none() {
                            b.items.insert(at, summary);
                        }
                        if d.dirty {
                            s.save_note(cx)
                        }
                    }
                    other => {
                        d.dirty = true;
                        b.error = Some(if let Ok(Reply::Conflict { current }) = other {
                            b.conflict = Some(current);
                            "This note changed elsewhere."
                        } else {
                            "The last changes aren’t saved yet."
                        });
                    }
                }
                cx.notify();
            });
        }));
    }

    fn book_action(&mut self, call: Book, w: &mut Window, cx: &mut Context<Self>) {
        let scope = self.store.scope().0;
        let run = self.store.link.book(call);
        self.places.books.action = Some(cx.spawn_in(w, async move |weak, cx| {
            let result = run.await;
            let _ = weak.update_in(cx, |s, w, cx| {
                if scope != s.store.scope().0 {
                    return;
                }
                match result {
                    Ok(Reply::Applied { summary, .. }) => {
                        if summary.trashed
                            && s.places.books.saving.is_none()
                            && s.places
                                .books
                                .doc
                                .as_ref()
                                .is_some_and(|d| d.summary.id == summary.id && !d.dirty)
                        {
                            s.places.books.doc = None;
                            s.places.books.mentions = None;
                        } else if let Some(d) = &mut s.places.books.doc
                            && d.summary.id == summary.id
                            && d.summary.revision == summary.revision
                        {
                            d.summary = summary;
                        }
                        s.list_notes(false, w, cx);
                    }
                    Ok(Reply::Record { record }) => {
                        s.take_answers(w, cx);
                        if let Some(note) = ResourceId::parse(&record.summary.id)
                            && let Some(card) = s
                                .cards()
                                .iter()
                                .find(|c| matches!(c.kind,p::CardKind::Note(id) if id==note))
                        {
                            s.bring_into_view(card.id, cx);
                        }
                        s.notice("Placed on the canvas", cx)
                    }
                    _ => s.notice("Couldn’t update the note", cx),
                }
                cx.notify()
            });
        }));
    }
    fn note_enter(&mut self, secondary: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.places.books.folder.clone() {
            {
                let folder = self
                    .places
                    .hands
                    .notes
                    .line
                    .as_ref()
                    .map(|l| l.0.read(cx).value().trim().to_string())
                    .unwrap_or_default();
                self.places
                    .books
                    .end_folder(&mut self.places.hands.notes.line);
                self.book_action(Book::File(id, folder), w, cx);
            }
        } else {
            let title = self.places.books.search.trim().to_owned();
            match self.places.books.items.first() {
                Some(i) if !secondary && !title.is_empty() => {
                    let id = i.id.clone();
                    self.read_note(Call::Get { id }, w, cx)
                }
                _ => self.start_note(&title, w, cx),
            }
        }
    }
    pub(super) fn clip_note(&mut self, picture: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.store.link.private {
            return;
        }
        let Some(card) = self.front_card() else {
            return self.bring(Panel::Notes, cx);
        };
        let Some(page) = self.page_state(card) else {
            return;
        };
        let nav = page.navigation;
        let url = page.url.clone();
        let image = picture
            .then(|| self.pages.borrow().note_picture(&self.store.link, card))
            .flatten();
        let selection = self.pages.borrow().task_selection(&self.store.link, card);
        let scope = self.store.scope().0;
        self.places.books.clip = Some(cx.spawn_in(w, async move |weak, cx| {
            async fn receive(
                recv: Option<tokio::sync::oneshot::Receiver<Option<String>>>,
            ) -> Option<String> {
                tokio::time::timeout(std::time::Duration::from_secs(2), recv?)
                    .await
                    .ok()?
                    .ok()?
            }
            let (selected, snapshot) =
                futures_util::future::join(receive(selection), receive(image)).await;
            let _ = weak.update_in(cx, |s, w, cx| {
                if s.store.scope().0 != scope
                    || !s
                        .page_state(card)
                        .is_some_and(|p| p.navigation == nav && p.url == url)
                {
                    return;
                }
                let Ok(mut address) = url::Url::parse(&url) else {
                    return;
                };
                if !matches!(address.scheme(), "http" | "https")
                    || !address.username().is_empty()
                    || address.password().is_some()
                {
                    return;
                }
                if (picture && snapshot.is_none()) || (!picture && selected.is_none()) {
                    return s.notice(
                        if picture {
                            "Couldn’t save this picture"
                        } else {
                            "Select a passage first"
                        },
                        cx,
                    );
                }
                let text = clean(selected.as_deref().unwrap_or(""))
                    .chars()
                    .take(16384)
                    .collect::<String>();
                if !text.trim().is_empty() {
                    let phrase = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let encoded = phrase
                        .chars()
                        .take(256)
                        .collect::<String>()
                        .bytes()
                        .map(|b| format!("%{b:02X}"))
                        .collect::<String>();
                    address.set_fragment(Some(&format!(":~:text={encoded}")));
                }
                let quote = if picture {
                    snapshot.unwrap_or_default()
                } else {
                    text.lines()
                        .map(|l| format!("> {}", literal(l)))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                let link = format!(
                    "[{}](<{}>)",
                    address.host_str().unwrap_or("Source"),
                    address
                );
                let body = format!("{quote}\n\n{link}\n");
                s.bring(Panel::Notes, cx);
                s.places.arriving = None;
                s.places.books.menu = false;
                if let Some(d) = &mut s.places.books.doc {
                    let at = d.body.len();
                    if !d.change(at..at, &format!("\n{body}"), false) {
                        return s.notice("This note is too long", cx);
                    }
                    let row = d.body.lines_len() - 1;
                    s.paragraph(row, 0, w, cx);
                    s.save_note(cx);
                } else {
                    s.read_note(command(body), w, cx);
                }
            });
        }));
    }
    fn reference(&mut self, target: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = target.strip_prefix("note:") {
            self.read_note(Call::Get { id: id.into() }, w, cx)
        } else if let Some(id) = target
            .strip_prefix("workspace:")
            .and_then(p::WorkspaceId::parse)
        {
            if self.store.state.places.active.iter().any(|r| r.id == id) {
                self.show_panel(None, cx);
                self.enter_workspace(id, w, cx)
            }
        } else if let Some(id) = target.strip_prefix("task:").and_then(ResourceId::parse) {
            self.open_pin(id, w, cx)
        } else if let Some(id) = target.strip_prefix("page:").and_then(p::CardId::parse) {
            if self.card(id).is_some() {
                self.show_panel(None, cx);
                self.open_card(id, w, cx)
            }
        } else if (target.starts_with("https://") || target.starts_with("http://"))
            && p::valid_url(target)
        {
            self.open_page(target.into(), p::Origin::Field)
        }
    }

    fn make_check_task(&mut self, row: usize, title: String, _cx: &mut Context<Self>) {
        let Some(d) = &self.places.books.doc else {
            return;
        };
        let note = d.summary.id.clone();
        let before = d.body.slice_line(row).to_string();
        let id = ResourceId::generate();
        let task = p::Task {
            id,
            title: title.clone(),
            notes: String::new(),
            due: Some(self.today()),
            due_time: None,
            deadline: None,
            repeat: None,
            project: None,
            plan: Default::default(),
            context: p::TaskContext {
                owner: p::Owner::Person,
                workspace: self.workspace(),
                cards: vec![],
                source: None,
                watch: None,
            },
            state: p::TaskState::Ready,
            run: false,
            review: false,
        };
        self.then(
            Ask::Planner(
                self.store.state.revision,
                p::PlannerEdit::Add(vec![task], None),
            ),
            move |s, saved, _, cx| {
                if saved.is_some()
                    && let Some(d) = &mut s.places.books.doc
                    && d.summary.id == note
                    && row < d.body.lines_len()
                    && d.body.slice_line(row) == before.as_str()
                {
                    let range = d.body.line_start_offset(row)..d.body.line_end_offset(row);
                    if d.change(
                        range,
                        &format!("- [ ] [{}](task:{id})", literal(&title)),
                        false,
                    ) {
                        s.save_note(cx)
                    }
                    cx.notify();
                }
            },
        );
    }
}
fn literal(line: &str) -> String {
    let mut out = String::new();
    for c in line.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\')
        }
        out.push(c)
    }
    out
}

impl Shell {
    /// A picture, a page or a line, that has no words to write in.
    fn stands_alone(&self, row: usize) -> bool {
        let Some(d) = &self.places.books.doc else {
            return false;
        };
        if d.fence(row) {
            return true;
        }
        if d.in_code(row) {
            return false;
        }
        // A picture is a very long line, so only its beginning is read.
        let line = d.body.slice_line(row);
        let start: String = line.chars().take(4096).collect();
        (start.starts_with("![") && start.contains("](data:image/"))
            || start.trim_end() == "---"
            || words::rule(&start)
            || self.lone_page(&start).is_some()
    }

    /// A copied picture goes under the line one writes on.
    fn paste_picture(
        &mut self,
        item: &gpui::ClipboardItem,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picture = item.entries().iter().find_map(|entry| match entry {
            gpui::ClipboardEntry::Image(picture) => Some(picture.bytes.clone()),
            _ => None,
        });
        let Some(bytes) = picture else { return };
        let Some(d) = &self.places.books.doc else {
            return;
        };
        let note = d.summary.id.clone();
        let small = cx.background_executor().spawn(async move {
            use base64::Engine as _;
            let bytes = crate::media::small_jpeg(&bytes)?;
            Some(base64::engine::general_purpose::STANDARD.encode(bytes))
        });
        self.places.books.clip = Some(cx.spawn_in(w, async move |weak, cx| {
            let small = small.await;
            let _ = weak.update_in(cx, |s, w, cx| {
                let Some(data) = small else {
                    return s.notice("Couldn’t read this picture", cx);
                };
                let doc = s.places.books.doc.as_mut();
                // A new note has got its file meanwhile.
                let Some(d) = doc.filter(|d| d.summary.id == note || note.is_empty()) else {
                    return;
                };
                let row = d.row.min(d.body.lines_len() - 1);
                let at = d.body.line_end_offset(row);
                let bare = d.body.line_len(row) == 0;
                let line = format!("![Picture](data:image/jpeg;base64,{data})\n");
                let line = if bare { line } else { format!("\n{line}") };
                if !d.change(at..at, &line, false) {
                    return s.notice("This note has no more room for pictures", cx);
                }
                s.paragraph(row + 2 - usize::from(bare), 0, w, cx);
                s.save_note(cx);
            });
        }));
    }

    fn step_paragraph(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let at = self.caret(cx);
        let doc = self.places.books.doc.as_mut();
        if let Some((row, cell, at)) = doc.and_then(|d| d.step(back, at)) {
            self.write_in(row, cell, at..at, false, w, cx);
            self.save_note(cx);
        }
    }

    /// What the menu at the caret offers: kinds of lines behind a slash, or
    /// things to mention behind an @.
    fn note_offers(&self, cx: &gpui::App) -> Option<(bool, Vec<Offer>)> {
        let d = self.places.books.doc.as_ref()?;
        let field = d.input.as_ref()?.0.read(cx);
        let raw = d.writing.words.text();
        let at = field.cursor();
        if d.in_code(d.row) || field.is_composing() || !field.selected_range().is_empty() {
            return None;
        }
        if let Some(query) = commands::slash(raw, at) {
            let blocks = commands::matching(query).into_iter();
            let blocks = blocks.filter(|(_, mark)| d.writing.cell.is_none() || mark.is_empty());
            let items: Vec<_> = blocks
                .map(|(name, mark)| (gpui::SharedString::from(name), "", mark.to_owned()))
                .collect();
            return (!items.is_empty()).then_some((false, items));
        }
        let before = raw.get(..at)?.strip_suffix('@')?;
        if before.ends_with(|c: char| c.is_alphanumeric()) {
            return None;
        }
        let items = self.pieces();
        (!items.is_empty()).then_some((true, items))
    }

    fn slash_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((mention, mut items)) = self.note_offers(cx) else {
            return false;
        };
        let Some(d) = &mut self.places.books.doc else {
            return false;
        };
        let choice = d.choice % items.len();
        match key {
            "enter" | "tab" => {
                let mark = items.swap_remove(choice).2;
                if mention {
                    self.insert_piece(&mark, w, cx)
                } else {
                    self.apply_block(&mark, true, w, cx)
                }
            }
            _ => {
                let step = if key == "down" { 1 } else { items.len() - 1 };
                d.choice = (choice + step) % items.len();
                d.choices.scroll_to_item(d.choice);
                cx.notify()
            }
        }
        true
    }

    /// Keys that stand for a form. True where one was taken.
    fn paragraph_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Capture listeners still run when GPUI bypasses bindings for
        // character input. Polish AltGr+Z must reach the editor as ż.
        if cfg!(windows) && event.prefer_character_input {
            return false;
        }
        let k = &event.keystroke;
        let doc = self.places.books.doc.as_ref();
        if doc.is_none_or(|d| d.linking.is_some()) || !k.modifiers.secondary(cx) {
            return false;
        }
        use words::Face;
        match (k.key.as_str(), k.modifiers.shift, k.modifiers.alt) {
            ("y", false, false) | ("z", true, false) => self.step_paragraph(false, w, cx),
            ("z", false, false) => self.step_paragraph(true, w, cx),
            ("b", false, false) => self.toggle_face(Face::Bold, w, cx),
            ("i", false, false) => self.toggle_face(Face::Italic, w, cx),
            ("x", true, false) => self.toggle_face(Face::Strike, w, cx),
            ("e" | "`", false, false) => self.toggle_face(Face::Code, w, cx),
            ("k", false, false) => self.ask_link(w, cx),
            _ => match commands::shortcut(k) {
                Some(mark) => self.apply_block(mark, false, w, cx),
                None => return false,
            },
        }
        true
    }

    fn pieces(&self) -> Vec<Offer> {
        let mut pieces = vec![];
        let mut push = |label: &str, kind: &'static str, id: String| {
            let title = literal(label);
            let mark = if kind == "image" { "!" } else { "" };
            pieces.push((
                gpui::SharedString::from(label.to_owned()),
                kind,
                format!("{mark}[{title}]({kind}:{id}) "),
            ));
        };
        for c in self
            .cards()
            .iter()
            .filter(|c| matches!(c.kind, p::CardKind::Page(_) | p::CardKind::Image(_)))
            .take(4)
        {
            push(
                &c.title,
                if matches!(c.kind, p::CardKind::Image(_)) {
                    "image"
                } else {
                    "page"
                },
                c.id.to_string(),
            );
        }
        for r in self.places.books.items.iter().take(4) {
            push(&r.title, "note", r.id.clone());
        }
        for t in self.places.tasks.tasks.iter().take(4) {
            push(&t.title, "task", t.id.to_string());
        }
        for r in self.store.state.places.active.iter().take(4) {
            push(&r.name, "workspace", r.id.to_string());
        }
        pieces
    }
    fn insert_piece(&mut self, mark: &str, w: &mut Window, cx: &mut Context<Self>) {
        let at = self.caret(cx);
        let Some(d) = &mut self.places.books.doc else {
            return;
        };
        d.caret = at;
        let typed = d.writing.words.text().get(..at);
        if typed.is_some_and(|t| t.ends_with('@')) {
            self.insert_source(at - 1..at, mark, w, cx)
        }
    }
}
#[cfg(feature = "measure")]
pub(in crate::shell) fn cost() -> anyhow::Result<()> {
    use crate::shell::{bench, measure};
    bench::run(|b| {
        let body = (0..10000)
            .map(|i| {
                format!("Line {i} of the **winter exhibition**. A second proof in the morning.")
            })
            .collect::<Vec<_>>()
            .join("\n");
        b.update(|s, w, cx| {
            s.show_panel(Some(Panel::Notes), cx);
            s.places.books.loaded = true;
            s.read_note(command(body), w, cx);
        })?;
        b.settle(
            |s| s.places.books.error.is_none(),
            |s| s.places.books.doc.is_some(),
        )?;
        let draw = |b: &mut bench::Bench| {
            b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))
        };
        b.update(|s, w, cx| s.paragraph(5000, 0, w, cx))?;
        for _ in 0..8 {
            draw(b)?;
        }
        for typing in [true, false] {
            let mut times = Vec::new();
            for i in 0..130 {
                let start = std::time::Instant::now();
                b.update(|s, w, cx| {
                    let d = s.places.books.doc.as_ref().unwrap();
                    if typing {
                        let input = d.input.as_ref().unwrap().0.clone();
                        input.update(cx, |v, cx| v.insert("a", w, cx));
                    } else {
                        d.list.scroll_to_reveal_item(5000 + i * 16);
                        cx.notify();
                    }
                })?;
                draw(b)?;
                if i >= 10 {
                    times.push(start.elapsed().as_secs_f64() * 1000.);
                }
                b.cx.run_until_parked();
            }
            println!(
                "10000 lines {} {}",
                if typing { "typing" } else { "scrolling" },
                measure::stats(times)?
            );
            b.settle(
                |s| s.places.books.error.is_none(),
                |s| s.places.books.saving.is_none(),
            )?;
        }
        anyhow::ensure!(
            b.read(|s| s
                .places
                .books
                .doc
                .as_ref()
                .unwrap()
                .body
                .slice_line(5000)
                .len())
                > 160
        );
        Ok(())
    })
}

impl Books {
    pub(super) fn current_note(&self) -> Option<ResourceId> {
        ResourceId::parse(&self.doc.as_ref()?.summary.id)
    }
    pub(super) fn focused_editor(
        &self,
        w: &Window,
        cx: &gpui::App,
    ) -> Option<crate::shell::voice::Editor> {
        use gpui::Focusable as _;
        let input = &self.doc.as_ref()?.input.as_ref()?.0;
        input
            .read(cx)
            .focus_handle(cx)
            .is_focused(w)
            .then(|| crate::shell::voice::Editor::Area(input.clone()))
    }
}

impl super::PlacesState {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn notes_kept(&self) -> usize {
        self.books.items.len()
    }
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn shows_text(&self, text: &str) -> bool {
        self.books
            .doc
            .as_ref()
            .is_some_and(|d| d.input.is_some() && d.body == text)
    }
}

#[cfg(any(test, all(debug_assertions, feature = "check-app")))]
impl Shell {
    pub(in crate::shell) fn show_all_notes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.show_notes(w, cx)
    }
    /// Pastes in place of the line one writes in.
    pub(in crate::shell) fn write_paragraph(
        &mut self,
        value: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(d) = &mut self.places.books.doc {
            let row = d.row;
            d.writing.before.clear();
            d.writing.words = Default::default();
            d.store(false);
            self.paragraph(row, 0, w, cx);
            self.paste_here(&gpui::ClipboardItem::new_string(value.into()), w, cx);
        }
    }
}

/// What the pictures do in place of a hand.
#[cfg(test)]
impl Shell {
    pub(in crate::shell) fn notes_listed(&self) -> usize {
        self.places.books.items.len()
    }
    pub(in crate::shell) fn list_notes_again(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.list_notes(false, w, cx)
    }
    pub(in crate::shell) fn note_named(&self, title: &str) -> Option<ResourceId> {
        let note = self.places.books.items.iter().find(|n| n.title == title)?;
        ResourceId::parse(&note.id)
    }
    pub(in crate::shell) fn note_menu(
        &mut self,
        id: Option<ResourceId>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = id {
            let at = gpui::point(
                w.viewport_size().width * 0.86,
                w.viewport_size().height * 0.3,
            );
            self.open_menu(crate::shell::menu::Subject::Note(id), at, w, cx)
        }
    }
    pub(in crate::shell) fn open_named_note(
        &mut self,
        title: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.note_named(title) {
            self.read_note(Call::Get { id: id.to_string() }, w, cx)
        }
    }
    pub(in crate::shell) fn write_line(
        &mut self,
        row: usize,
        words: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paragraph(row, 0, w, cx);
        self.write_paragraph(words, w, cx)
    }
    pub(in crate::shell) fn mark_line(
        &mut self,
        row: usize,
        range: std::ops::Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paragraph(row, 0, w, cx);
        let doc = self.places.books.doc.as_ref();
        if let Some((field, _)) = doc.and_then(|d| d.input.as_ref()) {
            let set = |f: &mut TextareaState, cx: &mut Context<TextareaState>| {
                f.set_selected_range(range, cx)
            };
            field.clone().update(cx, set)
        }
    }
    pub(in crate::shell) fn notes_fail(&mut self, cx: &mut Context<Self>) {
        let b = &mut self.places.books;
        if let Some(d) = &mut b.doc {
            d.dirty = true;
        }
        b.error = Some("The last changes aren’t saved yet.");
        cx.notify()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn polish_altgr_z_leaves_the_previous_edit_for_ctrl_z() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.update(|s, w, cx| {
                s.show_panel(Some(Panel::Notes), cx);
                s.places.books.loaded = true;
                s.read_note(command(String::new()), w, cx);
            })?;
            b.settle(
                |s| s.places.books.error.is_none(),
                |s| s.places.books.doc.is_some(),
            )?;
            b.update(|s, w, cx| {
                let d = s.places.books.doc.as_mut().unwrap();
                d.change(0..0, "keep", true);
                s.paragraph(0, 4, w, cx);
                for (keys, character, expected) in
                    [("ctrl-alt-z", true, "keep"), ("ctrl-z", false, "")]
                {
                    let event = gpui::KeyDownEvent {
                        keystroke: gpui::Keystroke::parse(keys).unwrap(),
                        prefer_character_input: character,
                        is_held: false,
                    };
                    s.paragraph_key(&event, w, cx);
                    assert_eq!(
                        s.places.books.doc.as_ref().unwrap().body.to_string(),
                        expected
                    );
                }
            })
        })
    }

    #[test]
    fn pasted_markup_cannot_insert_a_reference_or_reverse_the_source() {
        let text = clean("first\r\n\0\u{202e}[a](task:secret)");
        assert_eq!(text, "first\n[a](task:secret)");
        assert!(zephium_host::product::paragraph(&literal(&text))
            .iter()
            .all(|run| run.link.is_none()));
    }

    /// A note to write in, the way a person does: `~` before a key, the rest
    /// letter by letter.
    fn writes(start: &str, steps: &[(&'static str, &str, &str)]) -> anyhow::Result<()> {
        use gpui::EntityInputHandler as _;
        crate::shell::bench::run(|b| {
            b.cx.update(crate::shell::bind_keys);
            b.update(|s, w, cx| {
                s.show_panel(Some(Panel::Notes), cx);
                s.places.books.loaded = true;
                s.read_note(command(start.into()), w, cx);
            })?;
            b.settle(
                |s| s.places.books.error.is_none(),
                |s| s.places.books.doc.is_some(),
            )?;
            b.update(|s, w, cx| s.paragraph(0, 0, w, cx))?;
            for (n, (does, body, line)) in steps.iter().enumerate() {
                if let Some(keys) = does.strip_prefix('~') {
                    let keys = keys.split(' ').map(gpui::Keystroke::parse);
                    let keys: Vec<_> = keys.map(|key| key.expect("a key")).collect();
                    for mut key in keys {
                        if cfg!(windows) && std::mem::take(&mut key.modifiers.platform) {
                            key.modifiers.control = true;
                        }
                        b.cx.update_window(b.window, |_, w, cx| {
                            w.draw(cx).clear(cx);
                            w.dispatch_keystroke(key, cx);
                        })?;
                        b.cx.run_until_parked();
                    }
                } else {
                    for c in does.chars() {
                        b.update(|s, w, cx| {
                            let field = s.places.books.doc.as_ref().unwrap();
                            let field = field.input.as_ref().unwrap().0.clone();
                            field.update(cx, |f, cx| {
                                f.replace_text_in_range(None, &c.to_string(), w, cx)
                            })
                        })?;
                        b.cx.run_until_parked();
                    }
                }
                b.update(|s, _, cx| {
                    let d = s.places.books.doc.as_ref().unwrap();
                    let field = d.input.as_ref().unwrap().0.read(cx);
                    let mut shown = field.value().to_string();
                    shown.insert(field.cursor(), '|');
                    assert_eq!(
                        (d.body.to_string().as_str(), shown.as_str()),
                        (*body, *line),
                        "step {n}: {does}"
                    );
                })?;
            }
            Ok(())
        })
    }

    #[test]
    fn typed_marks_turn_into_the_thing_and_backspace_takes_it_back() -> anyhow::Result<()> {
        writes(
            "",
            &[
                ("# ", "# ", "|"),
                ("Light", "# Light", "Light|"),
                ("~home backspace", "Light", "|Light"),
                ("~end enter", "Light\n", "|"),
                ("the **west", "Light\nthe **west", "the **west|"),
                ("**", "Light\nthe **west**", "the west|"),
                (" wall", "Light\nthe **west** wall", "the west wall|"),
                ("~cmd-z", "Light\nthe **west**", "the west|"),
                ("~enter", "Light\nthe **west**\n", "|"),
                ("[] ", "Light\nthe **west**\n- [ ] ", "|"),
                ("paper", "Light\nthe **west**\n- [ ] paper", "paper|"),
                ("~enter", "Light\nthe **west**\n- [ ] paper\n- [ ] ", "|"),
                ("~enter", "Light\nthe **west**\n- [ ] paper\n", "|"),
                ("~backspace", "Light\nthe **west**\n- [ ] paper", "paper|"),
                ("~home backspace", "Light\nthe **west**\npaper", "|paper"),
                ("~backspace", "Light\nthe **west**paper", "the west|paper"),
            ],
        )
    }

    #[test]
    fn words_still_being_composed_are_left_alone() -> anyhow::Result<()> {
        use gpui::EntityInputHandler as _;
        crate::shell::bench::run(|b| {
            b.update(|s, w, cx| {
                s.show_panel(Some(Panel::Notes), cx);
                s.places.books.loaded = true;
                s.read_note(command("# **one**".into()), w, cx);
            })?;
            b.settle(
                |s| s.places.books.error.is_none(),
                |s| s.places.books.doc.is_some(),
            )?;
            b.update(|s, w, cx| s.paragraph(0, usize::MAX, w, cx))?;
            for (composed, text, body, shown) in [
                (true, "ni", "# **one**", "oneni"),
                (true, "ni h", "# **one**", "oneni h"),
                (false, "你好", "# **one你好**", "one你好"),
            ] {
                b.update(|s, w, cx| {
                    let field = s.places.books.doc.as_ref().unwrap();
                    let field = field.input.as_ref().unwrap().0.clone();
                    field.update(cx, |f, cx| match composed {
                        true => f.replace_and_mark_text_in_range(None, text, None, w, cx),
                        false => f.replace_text_in_range(None, text, w, cx),
                    })
                })?;
                b.cx.run_until_parked();
                b.update(|s, _, cx| {
                    let d = s.places.books.doc.as_ref().unwrap();
                    let field = d.input.as_ref().unwrap().0.read(cx);
                    assert_eq!(
                        (d.body.to_string().as_str(), field.value().as_ref()),
                        (body, shown)
                    );
                })?;
            }
            Ok(())
        })
    }

    #[test]
    fn plain_words_that_look_like_marks_stay_words() -> anyhow::Result<()> {
        writes(
            "",
            &[
                ("2 * 3 * 4", "2 * 3 * 4", "2 * 3 * 4|"),
                ("~enter", "2 * 3 * 4\n", "|"),
                ("-", "2 * 3 * 4\n-", "-|"),
                ("~backspace", "2 * 3 * 4\n", "|"),
                ("~cmd-b", "2 * 3 * 4\n", "|"),
                ("bo", "2 * 3 * 4\n**bo**", "bo|"),
                ("~cmd-b", "2 * 3 * 4\n**bo**", "bo|"),
                ("ld", "2 * 3 * 4\n**bo**ld", "bold|"),
            ],
        )
    }

    #[test]
    fn lists_go_on_count_and_go_in_and_out() -> anyhow::Result<()> {
        writes(
            "",
            &[
                ("1. a", "1. a", "a|"),
                ("~enter", "1. a\n2. ", "|"),
                ("b", "1. a\n2. b", "b|"),
                ("~tab", "1. a\n    1. b", "b|"),
                ("~shift-tab", "1. a\n2. b", "b|"),
                ("~up home", "1. a\n2. b", "|a"),
                ("~enter", "1. \n2. a\n3. b", "|a"),
                ("~up backspace", "\n1. a\n2. b", "|"),
            ],
        )
    }

    #[test]
    fn a_selection_over_lines_is_formed_copied_and_written_over() -> anyhow::Result<()> {
        writes(
            "# One\ntwo\n- three",
            &[
                (
                    "~right shift-down shift-down shift-right",
                    "# One\ntwo\n- three",
                    "t|hree",
                ),
                ("~cmd-b", "# O**ne**\n**two**\n- **t**hree", "t|hree"),
                ("~cmd-b", "# One\ntwo\n- three", "t|hree"),
                ("~cmd-c", "# One\ntwo\n- three", "t|hree"),
                ("X", "# OXhree", "OX|hree"),
                ("~end enter", "# OXhree\n", "|"),
                ("~cmd-v", "# OXhree\nne\ntwo\n- t", "t|"),
                ("~cmd-a backspace", "# ", "|"),
                ("~cmd-z", "# OXhree\nne\ntwo\n- t", "t|"),
            ],
        )
    }

    #[test]
    fn code_and_tables_are_written_in_place() -> anyhow::Result<()> {
        writes(
            "",
            &[
                ("```", "```\n\n```", "|"),
                ("a **b**", "```\na **b**\n```", "a **b**|"),
                ("~enter", "```\na **b**\n\n```", "|"),
                ("~enter", "```\na **b**\n```\n", "|"),
                ("/tab", "```\na **b**\n```\n/tab", "/tab|"),
                (
                    "~enter",
                    "```\na **b**\n```\n| Name | Value |\n| --- | --- |\n|  |  |",
                    "Name|",
                ),
                (
                    "A|B",
                    "```\na **b**\n```\n| A\\|B | Value |\n| --- | --- |\n|  |  |",
                    "A|B|",
                ),
                (
                    "~tab tab",
                    "```\na **b**\n```\n| A\\|B | Value |\n| --- | --- |\n|  |  |",
                    "|",
                ),
                (
                    "x",
                    "```\na **b**\n```\n| A\\|B | Value |\n| --- | --- |\n| x |  |",
                    "x|",
                ),
            ],
        )
    }

    #[test]
    fn paragraph_undo_consumes_one_document_step_per_key() -> anyhow::Result<()> {
        use crate::shell::bench::{run, Bench};
        use gpui::EntityInputHandler as _;

        fn press(b: &mut Bench, key: &'static str) -> anyhow::Result<()> {
            let key = gpui::Keystroke::parse(key)?;
            b.cx.update_window(b.window, |_, w, cx| {
                w.draw(cx).clear(cx);
                assert!(w.dispatch_keystroke(key, cx));
            })?;
            b.cx.run_until_parked();
            Ok(())
        }

        run(|b| {
            b.cx.update(crate::shell::bind_keys);
            b.update(|s, w, cx| {
                s.show_panel(Some(Panel::Notes), cx);
                s.places.books.loaded = true;
                s.read_note(command(String::new()), w, cx);
            })?;
            b.settle(
                |s| s.places.books.error.is_none(),
                |s| s.places.books.doc.is_some(),
            )?;
            press(b, "a")?;
            press(b, "b")?;
            b.update(|s, w, cx| {
                let d = s.places.books.doc.as_mut().unwrap();
                assert_eq!(d.undo.len(), 1);
                // Start a separate typing group without sleeping through the timeout.
                d.group = None;
                d.input.as_ref().unwrap().0.update(cx, |field, cx| {
                    field.replace_and_mark_text_in_range(None, "kanji", Some(5..5), w, cx);
                });
            })?;
            b.update(|s, w, cx| {
                let d = s.places.books.doc.as_ref().unwrap();
                assert_eq!(d.body.to_string(), "ab");
                d.input.as_ref().unwrap().0.update(cx, |field, cx| {
                    assert!(field.is_composing());
                    field.replace_text_in_range(None, "漢字", w, cx);
                });
            })?;
            b.read(|s| {
                let d = s.places.books.doc.as_ref().unwrap();
                assert_eq!(d.body.to_string(), "ab漢字");
                assert_eq!(d.undo.len(), 2);
            });
            let undo = if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            };
            for (key, body, line, steps) in [
                (undo, "ab", "ab", 1),
                ("x", "abx", "abx", 2),
                ("enter", "abx\n", "", 3),
                ("c", "abx\nc", "c", 4),
                ("d", "abx\ncd", "cd", 4),
                (undo, "abx\n", "", 3),
                (undo, "abx", "abx", 2),
                (undo, "ab", "ab", 1),
                (undo, "", "", 0),
                (undo, "", "", 0),
                (
                    if cfg!(windows) {
                        "ctrl-y"
                    } else {
                        "cmd-shift-z"
                    },
                    "ab",
                    "ab",
                    1,
                ),
                (
                    if cfg!(windows) {
                        "ctrl-alt-2"
                    } else {
                        "cmd-alt-2"
                    },
                    "## ab",
                    "ab",
                    2,
                ),
                ("enter", "## ab\n", "", 3),
                ("/", "## ab\n/", "/", 4),
                ("q", "## ab\n/q", "/q", 4),
                ("enter", "## ab\n> ", "", 5),
                (
                    if cfg!(windows) {
                        "ctrl-alt-c"
                    } else {
                        "cmd-alt-c"
                    },
                    "## ab\n```\n\n```",
                    "",
                    6,
                ),
                // Nothing is written there yet, so there is nothing to break.
                ("enter", "## ab\n```\n\n```", "", 6),
                ("e", "## ab\n```\ne\n```", "e", 7),
                ("enter", "## ab\n```\ne\n\n```", "", 8),
                (
                    if cfg!(windows) {
                        "ctrl-alt-0"
                    } else {
                        "cmd-alt-0"
                    },
                    "## ab\ne\n",
                    "",
                    9,
                ),
                (undo, "## ab\n```\ne\n\n```", "", 8),
            ] {
                press(b, key)?;
                b.update(|s, _, cx| {
                    let d = s.places.books.doc.as_ref().unwrap();
                    assert_eq!(d.body.to_string(), body);
                    assert_eq!(d.input.as_ref().unwrap().0.read(cx).value().as_ref(), line);
                    assert_eq!(d.undo.len(), steps);
                })?;
            }
            Ok(())
        })
    }

    #[test]
    fn first_note_survives_a_late_profile_and_a_lost_create_reply() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            let _task = b.update(|s, _, cx| {
                let scope = s.store.scope().0;
                cx.spawn(async move |weak, cx| {
                    let create = command(String::new());
                    let attempt = std::cell::Cell::new(0);
                    let result = super::super::load(&weak, cx, scope, |link| {
                        let n = attempt.replace(attempt.get() + 1);
                        let reply = (n != 0).then(|| link.book(Book::Call(create.clone())));
                        async move {
                            match (n, reply) {
                                (_, None) => Err(p::Error::Missing),
                                // Creation is queued synchronously. Drop its receiver.
                                (1, Some(_)) => Err(p::Error::Unavailable),
                                (_, Some(reply)) => reply.await,
                            }
                        }
                    })
                    .await;
                    assert!(matches!(result, Ok(Reply::Applied { .. })));
                    let _ = weak.update(cx, |s, cx| s.show_panel(Some(Panel::Notes), cx));
                })
            })?;
            b.cx.run_until_parked();
            b.cx.advance_clock(std::time::Duration::from_secs(1));
            b.cx.run_until_parked();
            b.cx.advance_clock(std::time::Duration::from_secs(1));
            b.settle(
                |s| s.places.books.error.is_none(),
                // Beside a page the notes stand first, so none is opened.
                |s| s.places.books.loaded && !s.places.books.items.is_empty(),
            )?;
            assert_eq!(b.read(|s| s.places.books.items.len()), 1);
            Ok(())
        })
    }

    #[test]
    fn opening_a_canvas_note_reads_its_saved_text_including_the_last_edit() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.update(|s, _, _| s.new_note("# Proof".into()))?;
            b.settle(|_| true, |s| !s.notes.is_empty() && s.focus_note.is_none())?;
            let id = b.update(|s, w, cx| {
                let (&id, (note, _)) = s.notes.iter().next().unwrap();
                note.update(cx, |v, cx| v.write("two".into(), w, cx));
                id
            })?;
            b.cx.run_until_parked();
            b.update(|s, w, cx| s.open_card(id, w, cx))?;
            b.settle(
                |s| s.places.books.error.is_none(),
                |s| s.places.books.doc.is_some(),
            )?;
            assert_eq!(
                b.read(|s| s.places.books.doc.as_ref().unwrap().body.to_string()),
                "# Proof\n\ntwo"
            );
            Ok(())
        })
    }

    #[test]
    fn typing_and_pasting_are_separate_undo_steps_at_the_end_of_a_long_note() {
        let markdown = "Azul 日本語\n".repeat(9999);
        let mut d = Document::new(NoteRecord {
            summary: NoteSummary {
                id: ResourceId::generate().to_string(),
                revision: String::new(),
                title: "Azul".into(),
                preview: String::new(),
                pinned: false,
                trashed: false,
                editable: true,
                created_at: "0".into(),
                modified_at: "0".into(),
                path: "Azul.md".into(),
            },
            markdown: markdown.clone(),
        });
        d.row = 9999;
        let pos = d.body.line_start_offset(d.row);
        assert!(d.change(pos..pos, "茶", true));
        let pos = d.body.len();
        assert!(d.change(pos..pos, "。", true));
        let pos = d.body.len();
        assert!(d.change(pos..pos, "\n- item\n- item", false));
        d.step(true, 0);
        assert_eq!(d.body.slice_line(d.row).to_string(), "茶。");
        d.step(true, 0);
        assert_eq!(d.body.to_string(), markdown);
    }
}
