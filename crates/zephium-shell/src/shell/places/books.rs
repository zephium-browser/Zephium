//! A document is a persistent rope. Only its active paragraph owns an input.
use super::{Panel, Shell};
use crate::model::{Ask, ResourceId};
use gpui::{AppContext as _, Context, Entity, ListAlignment, ListState, Window};
use zephium_core::{
    notes::{
        NoteCall as Call, NoteQuery, NoteRecord, NoteResponse as Reply, NoteSummary, MAX_NOTE_BYTES,
    },
    product as p,
};
use zephium_host::product::Book;
use zephium_ui::parts::inline::{InputEvent, TextareaState};
use zephium_ui::parts::inline::{Rope, RopeExt};

mod commands;
mod draw;
mod list;

#[derive(Default)]
pub(super) struct Books {
    items: Vec<NoteSummary>,
    trash: bool,
    mentions: Option<String>,
    conflict: Option<NoteRecord>,
    copy: bool,
    pub(super) watching: Option<gpui::Task<()>>,
    resume: Option<String>,
    next: Option<String>,
    search: String,
    loaded: bool,
    opened: bool,
    menu: bool,
    pub(super) from: Option<zephium_canvas::model::Rect>,
    /// The note that gets a folder of its own.
    folder: Option<String>,
    before_folder: Option<super::Line>,
    doc: Option<Document>,
    listing: Option<gpui::Task<()>>,
    opening: Option<gpui::Task<()>>,
    saving: Option<gpui::Task<()>>,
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

    pub(super) fn reopen(&mut self, returning: bool) {
        self.listing = None;
        self.loaded = false;
        self.from = None;
        self.before_folder = None;
        self.folder = None;
        // The open note, or the list to find one.
        self.menu = !(returning && self.doc.is_some());
        if returning && self.doc.is_some() {
            return;
        }
        self.search.clear();
        if self.saving.is_none() && self.doc.as_ref().is_some_and(|d| !d.dirty) {
            self.resume = self.doc.take().map(|d| d.summary.id);
        }
    }
}

struct Picture {
    image: Option<std::sync::Arc<gpui::RenderImage>>,
    _task: gpui::Task<()>,
}
// Short, non-interactive paragraphs can reuse their parsed, colour-free runs
// while their neighbour is edited. Long lines and links stay out of the cache.
struct Prose {
    source: gpui::SharedString,
    plain: gpui::SharedString,
    spans: Vec<(std::ops::Range<usize>, gpui::HighlightStyle)>,
}
struct Document {
    prose: std::collections::BTreeMap<usize, Prose>,
    fences: Vec<usize>,
    summary: NoteSummary,
    body: Rope,
    choice: usize,
    choices: gpui::ScrollHandle,
    redo: Vec<(Rope, usize)>,
    undo: Vec<(Rope, usize)>,
    group: Option<std::time::Instant>,
    row: usize,
    growing: bool,
    checked: Option<usize>,
    input: Option<(Entity<TextareaState>, [gpui::Subscription; 2])>,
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
                .filter_map(|(i, s)| s.starts_with("```").then_some(i))
                .collect(),
            summary: record.summary,
            body,
            list,
            row: 0,
            growing: false,
            checked: None,
            images: Default::default(),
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
        for byte in self.body.chunks().flat_map(str::bytes) {
            if byte == b'\n' {
                row += 1;
                prefix = 0
            } else if byte == b'`' && prefix < 3 {
                prefix += 1;
                if prefix == 3 {
                    self.fences.push(row)
                }
            } else {
                prefix = 3
            }
        }
    }
    fn in_code(&self, row: usize) -> bool {
        self.fences.partition_point(|&i| i < row) % 2 == 1
    }
    fn change(&mut self, range: std::ops::Range<usize>, value: &str, typing: bool) -> bool {
        if self.body.len() - range.len() + value.len() > MAX_NOTE_BYTES || value.contains('\0') {
            return false;
        }
        let n = self.body.lines_len();
        let edited = self.body.offset_to_point(range.start).row;
        let now = std::time::Instant::now();
        if !typing
            || self
                .group
                .is_none_or(|last| now.duration_since(last) > std::time::Duration::from_secs(1))
        {
            if self.undo.len() == 64 {
                self.undo.remove(0);
            }
            self.undo.push((self.body.clone(), self.row));
        }
        self.redo.clear();
        self.choice = 0;
        self.group = typing.then_some(now);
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
            let fences = (edited..=last).filter(|&i| {
                self.body
                    .slice_line(i)
                    .chunks()
                    .flat_map(str::bytes)
                    .take(3)
                    .eq(b"```".iter().copied())
            });
            self.fences.splice(from..until, fences);
        }
        if count != n || value.contains('\n') {
            self.prose.retain(|i, _| *i < edited);
        } else {
            self.prose.remove(&edited);
        }
        if count != n {
            self.list.splice(
                edited..edited + 1 + n.saturating_sub(count),
                1 + count.saturating_sub(n),
            );
        }
        self.dirty = true;
        true
    }
    fn undo(&mut self) {
        if let Some((before, row)) = self.undo.pop() {
            self.redo.push((self.body.clone(), self.row));
            self.images.clear();
            self.prose.clear();
            self.body = before;
            self.restore_fences();
            self.list.reset(self.body.lines_len());
            self.row = row;
            self.group = None;
            self.dirty = true;
        }
    }
}

fn clean(source: &str) -> String {
    source.replace("\r\n","\n").replace('\r',"\n").chars().filter(|c|matches!(c,'\n'|'\t')||!c.is_control()&&!matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'|'\u{feff}')).collect()
}
fn format_selection(
    field: &Entity<TextareaState>,
    selected: std::ops::Range<usize>,
    left: &str,
    right: &str,
    w: &mut Window,
    cx: &mut Context<Shell>,
) {
    field.update(cx, |v, cx| {
        let raw = v.value();
        if let Some(value) = raw.get(selected.clone()) {
            let start = selected.start;
            let undo = raw[..start].ends_with(left) && raw[selected.end..].starts_with(right);
            if undo {
                v.set_selected_range(start - left.len()..selected.end + right.len(), cx);
                v.replace(value.to_string(), w, cx);
                v.set_selected_range(start - left.len()..start - left.len() + value.len(), cx);
            } else {
                v.set_selected_range(selected, cx);
                v.replace(format!("{left}{value}{right}"), w, cx);
                v.set_selected_range(start + left.len()..start + left.len() + value.len(), cx);
            }
            v.focus(w, cx)
        }
    })
}
fn paste(source: &str) -> String {
    let text = clean(source);
    if (text.starts_with("https://") || text.starts_with("http://"))
        && !text.contains(['<', '>'])
        && !text.contains(char::is_whitespace)
        && p::valid_url(&text)
    {
        format!("<{text}>")
    } else {
        text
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
                    if s.store.scope().0 != scope || s.places.open != Some(Panel::Notes) {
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
                        if s.store.scope().0.profile != profile
                            || s.places.open != Some(Panel::Notes)
                        {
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
                    {
                        if let Some(id) = b
                            .resume
                            .take()
                            .filter(|_| search.is_empty() && !more && !s.panel_beside())
                        {
                            s.read_note(Call::Get { id }, w, cx);
                        } else if s.panel_beside() && !s.places.books.items.is_empty() {
                            // Beside a page the list stands first.
                        } else if let Some(note) = s.places.books.items.iter().find(|r| r.editable)
                        {
                            let id = note.id.clone();
                            s.read_note(Call::Get { id }, w, cx);
                        } else if !s.places.books.opened
                            && s.places.books.items.is_empty()
                            && search.is_empty()
                            && !more
                        {
                            s.read_note(command(String::new()), w, cx);
                        }
                    }
                } else {
                    b.error = Some("Couldn’t load notes");
                }
                cx.notify()
            });
        }));
    }
    pub(crate) fn canvas_note_changed(
        &mut self,
        id: ResourceId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let b = &self.places.books;
        if self.places.open == Some(Panel::Notes)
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
        self.show_panel(Some(Panel::Notes), cx);
        if self.places.open != Some(Panel::Notes) {
            return;
        }
        if from.overlaps(self.area().view) {
            self.places.whole = true;
            self.places.books.from = (!self.reduce()).then_some(from);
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
        let b = &mut self.places.books;
        if b.saving.is_some() || b.doc.as_ref().is_some_and(|d| d.dirty) {
            return self.notice("Save your changes before switching notes", cx);
        }
        b.menu = false;
        b.resume = None;
        let created = match &call {
            Call::Create { markdown, .. } => Some(markdown.clone()),
            _ => None,
        };
        let scope = self.store.scope().0;
        b.opening = Some(cx.spawn_in(w, async move |weak, cx| {
            let answer = load_note(&weak, cx, scope, call).await;
            let _ = weak.update_in(cx, |s, w, cx| {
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
                b.opened = true;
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
                if s.places.open == Some(Panel::Notes) {
                    if let Some((row, at)) = caret
                        && let Some(d) = &b.doc
                    {
                        let row = row.min(d.body.lines_len().saturating_sub(1));
                        s.paragraph(row, at, w, cx)
                    } else if empty {
                        s.paragraph(0, 0, w, cx)
                    }
                }
                cx.notify()
            });
        }));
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
        let copy = b.copy;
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
        d.dirty = false;
        b.saving = Some(cx.spawn(async move |weak, cx| {
            let answer = write.await;
            let _ = weak.update(cx, |s, cx| {
                let b = &mut s.places.books;
                b.saving = None;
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

    fn paragraph(&mut self, row: usize, at: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.places.books.doc else {
            return;
        };
        if row >= d.body.lines_len() {
            return;
        }
        let line = d.body.slice_line(row).to_string();
        let mut at = at.min(line.len());
        while !line.is_char_boundary(at) {
            at -= 1;
        }
        let input = cx.new(|cx| {
            let mut field = TextareaState::new(w, cx)
                .auto_grow(1, 16)
                .placeholder("Write a note")
                .default_value(line);
            field.set_selected_range(at..at, cx);
            field.focus(w, cx);
            field
        });
        d.row = row;
        d.growing = false;
        d.group = None;
        d.list.scroll_to_reveal_item(row);
        let sub = cx.subscribe_in(&input, w, move |s, input, event: &InputEvent, w, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let Some(d) = &mut s.places.books.doc else {
                return;
            };
            if d.input.as_ref().is_none_or(|i| i.0 != *input) {
                return;
            }
            let raw = input.read(cx).value();
            let start = d.body.line_start_offset(row);
            let end = d.body.line_end_offset(row);
            let mut value = raw.to_string();
            let mut caret = input.read(cx).cursor();
            if !value.is_char_boundary(caret) {
                caret = value.len();
            }
            if matches!(value.as_str(), "[x] " | " [x] " | "[X] ") {
                value = "- [x] ".into();
                caret = value.len();
            }
            if value == "[] " || value == "[ ] " {
                value = "- [ ] ".into();
                caret = value.len();
            }
            if value.contains('\n') && !d.in_code(row) {
                let before = &value[..caret];
                let prefix = ["- [ ] ", "- [x] ", "- ", "* ", "> "]
                    .into_iter()
                    .find(|p| value.starts_with(p))
                    .or_else(|| commands::number(&value));
                if value.matches('\n').count() == 1
                    && before.ends_with('\n')
                    && let Some(prefix) = prefix
                {
                    if before.trim_end_matches('\n') == prefix {
                        value.replace_range(..caret, "");
                        caret = 0;
                    } else {
                        let next = prefix
                            .strip_suffix(". ")
                            .and_then(|n| n.parse::<u32>().ok())
                            .map_or_else(|| prefix.replace('x', " "), |n| format!("{}. ", n + 1));
                        value.insert_str(caret, &next);
                        caret += next.len();
                    }
                }
            }
            if value == "# " || value == "## " {
                d.growing = true;
            }
            if !d.change(start..end, &value, !value.contains('\n')) {
                s.paragraph(row, usize::MAX, w, cx);
                return s.notice("This note is too long", cx);
            }
            if value.contains('\n') || value != raw.as_ref() {
                let prefix = &value[..caret];
                s.paragraph(
                    row + prefix.matches('\n').count(),
                    prefix.rsplit('\n').next().unwrap_or("").len(),
                    w,
                    cx,
                );
            }
            if s.places.books.error.is_none() {
                s.save_note(cx)
            }
            gpui::App::notify(cx, s.window_layer.entity_id());
        });
        let mut selected = at..at;
        let selection = cx.observe(&input, move |_, input, cx| {
            let range = input.read(cx).selected_range();
            if range != selected {
                let show = !range.is_empty() || !selected.is_empty();
                selected = range;
                if show {
                    cx.notify()
                }
            }
        });
        d.input = Some((input, [sub, selection]));
        cx.notify();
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
                    .line
                    .as_ref()
                    .map(|l| l.0.read(cx).value().trim().to_string())
                    .unwrap_or_default();
                self.places.books.end_folder(&mut self.places.line);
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
            return self.show_panel(Some(Panel::Notes), cx);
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
                let current = s.places.books.doc.take();
                s.show_panel(Some(Panel::Notes), cx);
                s.places.books.doc = current;
                s.places.moved.retain(|p| *p != Panel::Notes);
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
    /// Beside a page the note stays, for what it speaks of to stand next to it.
    fn leave_notes(&mut self, cx: &mut Context<Self>) {
        if !self.panel_beside() {
            self.show_panel(None, cx)
        }
    }
    fn reference(&mut self, target: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = target.strip_prefix("note:") {
            self.read_note(Call::Get { id: id.into() }, w, cx)
        } else if let Some(id) = target
            .strip_prefix("workspace:")
            .and_then(p::WorkspaceId::parse)
        {
            if self.store.state.places.active.iter().any(|r| r.id == id) {
                self.leave_notes(cx);
                self.enter_workspace(id, w, cx)
            }
        } else if let Some(id) = target.strip_prefix("task:").and_then(ResourceId::parse) {
            self.open_pin(id, w, cx)
        } else if let Some(id) = target.strip_prefix("page:").and_then(p::CardId::parse) {
            if self.card(id).is_some() {
                self.leave_notes(cx);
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
    /// A picture or a page, that has no words to write in.
    fn stands_alone(&self, row: usize) -> bool {
        let Some(d) = &self.places.books.doc else {
            return false;
        };
        if d.in_code(row) {
            return false;
        }
        // A picture is a very long line, so only its beginning is read.
        let line = d.body.slice_line(row);
        let start: String = line.chars().take(4096).collect();
        (start.starts_with("![") && start.contains("](data:image/"))
            || self.lone_page(&start).is_some()
    }

    /// A copied picture goes under the line one writes on.
    fn paste_picture(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let picture = item.entries().iter().find_map(|entry| match entry {
            gpui::ClipboardEntry::Image(picture) => Some(picture.bytes.clone()),
            _ => None,
        });
        let (Some(bytes), None) = (picture, item.text().filter(|t| !t.is_empty())) else {
            return;
        };
        cx.stop_propagation();
        let Some(note) = self.places.books.current_note() else {
            return;
        };
        let small = cx.background_executor().spawn(async move {
            use base64::Engine as _;
            let bytes = crate::media::small_jpeg(&bytes)?;
            Some(base64::engine::general_purpose::STANDARD.encode(bytes))
        });
        self.places.books.clip = Some(cx.spawn_in(w, async move |weak, cx| {
            let small = small.await;
            let _ = weak.update_in(cx, |s, w, cx| {
                if s.places.books.current_note() != Some(note) {
                    return;
                }
                let Some(data) = small else {
                    return s.notice("Couldn’t read this picture", cx);
                };
                let Some(d) = &mut s.places.books.doc else {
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

    fn undo_paragraph(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        w.prevent_default();
        cx.stop_propagation();
        let Some(d) = &mut self.places.books.doc else {
            return;
        };
        if d.undo.is_empty() {
            return;
        }
        d.undo();
        let row = d.row;
        self.paragraph(row, usize::MAX, w, cx);
        self.save_note(cx);
    }

    fn slash_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(d) = &mut self.places.books.doc else {
            return false;
        };
        let Some((field, _)) = &d.input else {
            return false;
        };
        let field = field.read(cx);
        let raw = field.value();
        if d.in_code(d.row) {
            return false;
        }
        let Some(query) = commands::slash(&raw, field.cursor()) else {
            return false;
        };
        let choices = commands::matching(query);
        if choices.is_empty() || field.is_composing() {
            return false;
        }
        w.prevent_default();
        cx.stop_propagation();
        match key {
            "enter" | "tab" => {
                let mark = choices[d.choice % choices.len()].1;
                self.apply_block(mark, true, w, cx)
            }
            _ => {
                d.choice =
                    (d.choice + if key == "down" { 1 } else { choices.len() - 1 }) % choices.len();
                d.choices.scroll_to_item(d.choice);
                cx.notify()
            }
        }
        true
    }
    fn paragraph_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Capture listeners still run when GPUI bypasses bindings for
        // character input. Polish AltGr+Z must reach the editor as ż.
        if cfg!(windows) && event.prefer_character_input {
            return;
        }
        let Some(d) = &mut self.places.books.doc else {
            return;
        };
        let Some((field, _)) = &d.input else { return };
        let k = &event.keystroke;
        if k.modifiers.secondary(cx) {
            if k.key == "y" || (k.key == "z" && k.modifiers.shift) {
                return self.redo_paragraph(w, cx);
            }
            if let Some(mark) = commands::shortcut(k) {
                w.prevent_default();
                cx.stop_propagation();
                return self.apply_block(mark, false, w, cx);
            }
            let pair = match k.key.as_str() {
                "b" => Some(("**", "**")),
                "i" => Some(("*", "*")),
                "k" => Some(("[", "](https://)")),
                "x" if k.modifiers.shift => Some(("~~", "~~")),
                "e" | "`" => Some(("`", "`")),
                _ => None,
            };
            let selected = field.read(cx).selected_range();
            if let Some((left, right)) = pair {
                format_selection(field, selected, left, right, w, cx);
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
        }
        if matches!(k.key.as_str(), "enter" | "down" | "up" | "tab")
            && self.slash_key(k.key.as_str(), w, cx)
        {
            return;
        }
        let Some(d) = &self.places.books.doc else {
            return;
        };
        let (row, last) = (d.row, d.body.lines_len());
        // What has no words of its own is stepped over.
        let above = (0..row).rev().find(|&r| !self.stands_alone(r));
        let below = (row + 1..last).find(|&r| !self.stands_alone(r));
        let alone = row > 0 && self.stands_alone(row - 1);
        let Some(d) = &mut self.places.books.doc else {
            return;
        };
        let Some((field, _)) = &d.input else { return };
        let field = field.read(cx);
        let cursor = field.cursor();
        let start = d.body.line_start_offset(row);
        let end = d.body.line_end_offset(row);
        let (next, caret) = match k.key.as_str() {
            "z" if k.modifiers.secondary(cx) => return self.undo_paragraph(w, cx),
            "up" if above.is_some() && !k.modifiers.modified() => {
                (above.unwrap_or_default(), cursor)
            }
            "down" if below.is_some() && !k.modifiers.modified() => {
                (below.unwrap_or_default(), cursor)
            }
            "backspace" if cursor == 0 && alone && field.selected_range().is_empty() => {
                self.drop_line(row - 1, cx);
                (row - 1, 0)
            }
            "backspace" if cursor == 0 && start > 0 && field.selected_range().is_empty() => {
                let at = d.body.line_len(row - 1);
                d.row -= 1;
                d.change(start - 1..start, "", false);
                (row - 1, at)
            }
            "delete"
                if start + cursor == end
                    && end < d.body.len()
                    && field.selected_range().is_empty() =>
            {
                d.change(end..end + 1, "", false);
                (row, cursor)
            }
            _ => return,
        };
        w.prevent_default();
        cx.stop_propagation();
        self.paragraph(next, caret, w, cx);
        self.save_note(cx);
    }

    fn pieces(&self) -> Vec<(String, &'static str, String)> {
        let mut pieces = vec![];
        let mut push = |label: &str, kind: &'static str, id: String| {
            let title = literal(label);
            let mark = if kind == "image" { "!" } else { "" };
            pieces.push((
                label.to_owned(),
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
        if let Some((field, _)) = self
            .places
            .books
            .doc
            .as_ref()
            .and_then(|d| d.input.as_ref())
        {
            field.update(cx, |field, cx| {
                let end = field.cursor();
                if end > 0 && matches!(field.value().as_bytes().get(end - 1), Some(b'/' | b'@')) {
                    field.set_selected_range(end - 1..end, cx);
                    field.replace(mark.to_owned(), w, cx);
                }
                field.focus(w, cx);
            });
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
    pub(in crate::shell) fn write_paragraph(
        &self,
        value: &str,
        w: &mut Window,
        cx: &mut gpui::App,
    ) {
        if let Some((field, _)) = self.books.doc.as_ref().and_then(|d| d.input.as_ref()) {
            field.update(cx, |input, cx| {
                input.set_selected_range(0..input.value().len(), cx);
                input.replace(value.to_owned(), w, cx)
            });
        }
    }

    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn shows_text(&self, text: &str) -> bool {
        self.books
            .doc
            .as_ref()
            .is_some_and(|d| d.input.is_some() && d.body == text)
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
        let doc = self.places.books.doc.as_ref();
        if let Some((field, _)) = doc.and_then(|d| d.input.as_ref()) {
            field.clone().update(cx, |field, cx| {
                field.set_selected_range(0..field.value().len(), cx);
                field.replace(words.to_owned(), w, cx)
            })
        }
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
    pub(in crate::shell) fn show_all_notes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.show_notes(w, cx)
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
                    "## ab",
                    2,
                ),
                ("enter", "## ab\n", "", 3),
                ("/", "## ab\n/", "/", 4),
                ("q", "## ab\n/q", "/q", 4),
                ("enter", "## ab\n> ", "> ", 5),
                (
                    if cfg!(windows) {
                        "ctrl-alt-c"
                    } else {
                        "cmd-alt-c"
                    },
                    "## ab\n```\n> \n```",
                    "> ",
                    6,
                ),
                ("enter", "## ab\n```\n> \n\n```", "", 7),
                (
                    if cfg!(windows) {
                        "ctrl-alt-0"
                    } else {
                        "cmd-alt-0"
                    },
                    "## ab\n> \n",
                    "",
                    8,
                ),
                (undo, "## ab\n```\n> \n\n```", "", 7),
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
                |s| {
                    s.places
                        .books
                        .doc
                        .as_ref()
                        .is_some_and(|d| d.input.is_some())
                },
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
                note.update(cx, |v, cx| v.write(" two".into(), w, cx));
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
                "# Proof two"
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
        d.undo();
        assert_eq!(d.body.slice_line(d.row).to_string(), "茶。");
        d.undo();
        assert_eq!(d.body.to_string(), markdown);
    }
}
