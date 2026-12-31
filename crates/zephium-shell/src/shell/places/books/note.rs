//! The note that is open to write in, and what it needs around it. A window
//! has it among the person's places and the launcher in its one panel: the same
//! note, the same way to write, and one way to keep it.

use std::sync::Arc;

use gpui::{Focusable as _, RenderImage, SharedString};
use zephium_ui::parts::Lead;
use zephium_ui::tokens::Near;

use super::*;

/// The open note, and how far it is kept.
#[derive(Default)]
pub(crate) struct Note {
    pub(super) doc: Option<Document>,
    pub(super) saving: Option<gpui::Task<()>>,
    pub(super) receipt: Option<Shared<Kept>>,
    pub(super) clip: Option<gpui::Task<()>>,
    pub(super) conflict: Option<NoteRecord>,
    pub(super) copy: bool,
    pub(super) error: Option<&'static str>,
}

pub type Kept = BoxFuture<'static, Result<Reply, p::Error>>;

/// A note that was just kept. Whoever has it open too shows the new words.
pub(crate) struct Written(pub NoteSummary);

impl gpui::Global for Written {}

/// What the person wrote and nothing has kept yet.
pub struct Unsaved {
    pub previous: BoxFuture<'static, Option<NoteSummary>>,
    pub dirty: bool,
    pub body: Rope,
}

/// A page that a note speaks of, as it is known here.
#[derive(Default)]
pub(crate) struct Known {
    pub title: Option<SharedString>,
    pub picture: Option<Arc<RenderImage>>,
    pub icon: Option<Arc<RenderImage>>,
    /// What is watched on it.
    pub watched: Option<SharedString>,
}

/// What has a note open.
pub(crate) trait Desk: Sized + 'static {
    fn note(&self) -> &Note;
    fn note_mut(&mut self) -> &mut Note;
    /// Asks the notes for something, or to keep what was written.
    fn book(&self, call: Book) -> Kept;
    /// Whoever has it keeps the words in a way of their own.
    fn keeps_words(&mut self, _: &mut Context<Self>) -> bool {
        false
    }
    /// It is kept, and `new` where it had no file before.
    fn saved(&mut self, note: NoteSummary, new: bool, cx: &mut Context<Self>);
    /// Something was written: whatever says so elsewhere is drawn again.
    fn wrote(&self, _: &mut Context<Self>) {}
    /// After trouble with something else than keeping it.
    fn try_again(&mut self, w: &mut Window, cx: &mut Context<Self>);
    fn say(&mut self, words: &'static str, cx: &mut Context<Self>);
    /// How near it is, where it lies on a canvas.
    fn near(&self) -> Near {
        Near::HERE
    }
    /// How wide its lines are at most.
    fn wide(&self) -> gpui::Pixels {
        note_width()
    }
    /// It only lies there to be read, and nothing in it takes the pointer but
    /// its boxes: so many rows of each line are seen.
    fn held(&self) -> Option<usize> {
        None
    }
    /// The room above the first line, where what is scrolled away still passes.
    fn room_above(&self) -> gpui::Pixels {
        gpui::Pixels::ZERO
    }
    /// How much room to press on there is below the last line.
    fn room_below(&self) -> gpui::Pixels {
        zephium_ui::tokens::size::menu_wide()
    }
    /// What is said of the note under its heading, and after its last line.
    fn under_name(&self, _: gpui::Pixels, _: &Context<Self>) -> Option<gpui::AnyElement> {
        None
    }
    fn under_all(&self, _: &Context<Self>) -> Option<gpui::AnyElement> {
        None
    }
    /// A task that has a line of its own, where there is more to it than its
    /// name.
    fn draw_task(
        &self,
        _: usize,
        _: ResourceId,
        _: &str,
        _: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        None
    }
    fn still(&self) -> bool;
    fn day(&self) -> zephium_core::tasks::Date;
    fn room(&self) -> Option<p::WorkspaceId>;
    /// What a page is called by who has it open.
    fn page_name(&self, url: &str) -> Option<SharedString>;
    /// The address of a page on a workspace, and the page of an address.
    fn page_url(&self, card: p::CardId) -> Option<String>;
    fn page_at(&self, url: &str) -> Option<p::CardId>;
    fn known(&self, url: &str, card: Option<p::CardId>) -> Known;
    fn lead(&self, url: &str, name: &str) -> Lead;
    fn picture(&self, card: p::CardId) -> Option<Arc<RenderImage>>;
    fn task(&self, id: ResourceId, cx: &gpui::App) -> Option<super::super::TaskState>;
    fn tick(&mut self, id: ResourceId, done: bool, cx: &mut Context<Self>);
    fn add_task(
        &mut self,
        task: p::Task,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
    );
    /// Goes where a link in the note leads.
    fn follow(&mut self, target: &str, w: &mut Window, cx: &mut Context<Self>);
    /// What can be mentioned: its name, its kind and its number.
    fn pieces(&self, cx: &gpui::App) -> Vec<Offer>;
}

pub(super) struct Picture {
    pub(super) image: Option<std::sync::Arc<gpui::RenderImage>>,
    pub(super) _task: gpui::Task<()>,
}
// Lines that aren't written in keep their words while a neighbour is.
pub(super) struct Prose {
    pub(super) source: gpui::SharedString,
    pub(super) words: std::rc::Rc<words::Words>,
}

#[derive(Clone, Copy, Default)]
pub(super) enum TypingTime {
    #[default]
    Untimed,
    #[cfg(windows)]
    Key(u32),
    #[cfg(target_os = "macos")]
    Edit(std::time::Instant),
}

impl TypingTime {
    #[cfg(windows)]
    pub(super) fn key(cx: &gpui::App) -> Self {
        if cx.is_test() {
            // Synthetic events have no Windows message. Use their virtual
            // dispatch time in the same wrapping millisecond domain.
            let elapsed = cx
                .background_executor()
                .utc_now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            Self::Key(elapsed.as_millis() as u32)
        } else {
            Self::Key(zephium_system::message_time())
        }
    }

    fn paused_since(self, previous: Self) -> bool {
        match (self, previous) {
            #[cfg(windows)]
            (Self::Key(now), Self::Key(last)) => now.wrapping_sub(last) > 1000,
            #[cfg(target_os = "macos")]
            (Self::Edit(now), Self::Edit(last)) => {
                now.duration_since(last) > std::time::Duration::from_secs(1)
            }
            // Text services and synthetic input need not have a key event.
            _ => false,
        }
    }
}

pub(super) struct Document {
    pub(super) prose: std::collections::BTreeMap<usize, Prose>,
    pub(super) fences: Vec<usize>,
    /// Its headings, read once for each change of them.
    pub(super) heads: Option<std::rc::Rc<Vec<(usize, u8, gpui::SharedString)>>>,
    pub(super) summary: NoteSummary,
    pub(super) body: Rope,
    pub(super) choice: usize,
    pub(super) choices: gpui::ScrollHandle,
    pub(super) redo: Vec<write::Step>,
    pub(super) undo: Vec<write::Step>,
    pub(super) group: Option<TypingTime>,
    pub(super) pressed: TypingTime,
    pub(super) row: usize,
    pub(super) growing: bool,
    pub(super) checked: Option<usize>,
    pub(super) input: Option<(Entity<TextareaState>, [gpui::Subscription; 2])>,
    pub(super) writing: write::Line,
    /// Where the caret stood before the change that comes.
    pub(super) caret: usize,
    /// Where a selection over several lines began. It ends at the caret.
    pub(super) anchor: Option<write::Spot>,
    /// Where the pointer went down, and whether that line was written in.
    pub(super) press: Option<(write::Spot, bool)>,
    /// The address of the marked words, while one writes it.
    pub(super) linking: Option<(
        Entity<zephium_ui::parts::inline::InputState>,
        std::ops::Range<usize>,
        gpui::Subscription,
    )>,
    /// Where the words of each line stand on the screen.
    pub(super) places:
        std::rc::Rc<std::cell::RefCell<std::collections::BTreeMap<usize, gpui::TextLayout>>>,
    pub(super) list: ListState,
    pub(super) dirty: bool,
    pub(super) images: std::collections::BTreeMap<usize, Picture>,
}
impl Document {
    /// More lines than this fill any piece they are shown in.
    const SHORT: usize = 60;

    pub(super) fn new(record: NoteRecord) -> Self {
        let body = Rope::from_str(&record.markdown);
        let list = ListState::new(body.lines_len(), ListAlignment::Top, Default::default());
        // How high a short one is has to be known where it has only the room
        // that it needs.
        let list = if body.lines_len() <= Self::SHORT {
            list.measure_all()
        } else {
            list
        };
        Self {
            prose: Default::default(),
            heads: None,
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
            pressed: TypingTime::Untimed,
            dirty: false,
        }
    }
    // Undo swaps the whole rope. Ordinary edits only revisit the affected lines.
    pub(super) fn restore_fences(&mut self) {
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
    /// The headings in it, how deep each lies and where.
    pub(super) fn heads(&mut self) -> std::rc::Rc<Vec<(usize, u8, gpui::SharedString)>> {
        if let Some(heads) = &self.heads {
            return heads.clone();
        }
        let mut heads = Vec::new();
        for row in 0..self.body.lines_len() {
            let line = self.body.slice_line(row);
            let deep = line.chars().take(4).take_while(|c| *c == '#').count();
            if !(1..=3).contains(&deep) || line.chars().nth(deep) != Some(' ') || self.in_code(row)
            {
                continue;
            }
            let line = line.to_string();
            let mut said = String::new();
            for run in zephium_host::product::paragraph(line[deep..].trim()) {
                said.push_str(&run.text);
            }
            if !said.is_empty() {
                heads.push((row, deep as u8, said.into()));
            }
        }
        let heads = std::rc::Rc::new(heads);
        self.heads = Some(heads.clone());
        heads
    }
    pub(super) fn fenced(&self, row: usize) -> bool {
        let line = self.body.slice_line(row);
        let start = line.chunks().flat_map(str::bytes).take(3);
        start.eq(b"```".iter().copied()) && words::fence(&line.to_string())
    }
    pub(super) fn in_code(&self, row: usize) -> bool {
        self.fences.partition_point(|&i| i < row) % 2 == 1
    }
    pub(super) fn change(
        &mut self,
        range: std::ops::Range<usize>,
        value: &str,
        typing: bool,
    ) -> bool {
        let time = std::mem::take(&mut self.pressed);
        let long = self.body.len() - range.len() + value.len() > MAX_NOTE_BYTES;
        if long || value.contains('\0') || !self.summary.editable {
            return false;
        }
        // Keep the Mac's existing sampling point and precision. Only headless
        // edits provide a virtual timestamp in place of the system clock.
        #[cfg(target_os = "macos")]
        let time = match time {
            TypingTime::Untimed => TypingTime::Edit(std::time::Instant::now()),
            edit => edit,
        };
        if !typing || self.group.is_none_or(|last| time.paused_since(last)) {
            if self.undo.len() == 64 {
                self.undo.remove(0);
            }
            let now = self.now(self.caret);
            self.undo.push(now);
        }
        self.redo.clear();
        self.choice = 0;
        self.group = typing.then_some(time);
        self.put(range, value);
        true
    }
    pub(super) fn now(&self, at: usize) -> write::Step {
        write::Step {
            body: self.body.clone(),
            row: self.row,
            cell: self.writing.cell.unwrap_or(0),
            at,
        }
    }
    /// Changes the text as a part of the step before.
    pub(super) fn put(&mut self, range: std::ops::Range<usize>, value: &str) {
        let n = self.body.lines_len();
        let edited = self.body.offset_to_point(range.start).row;
        self.images.retain(|i, _| *i < edited);
        self.heads = None;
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
    pub(super) fn step(&mut self, back: bool, at: usize) -> Option<(usize, usize, usize)> {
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
        self.pressed = TypingTime::Untimed;
        self.dirty = true;
        Some((to.row, to.cell, to.at))
    }
}

impl Note {
    pub(crate) fn id(&self) -> Option<ResourceId> {
        ResourceId::parse(&self.doc.as_ref()?.summary.id)
    }

    /// Its first line says what it is called.
    pub(super) fn begins_with_name(&self) -> bool {
        let first = self.doc.as_ref().map(|d| d.body.slice_line(0));
        first.is_some_and(|line| {
            line.chars()
                .take(3)
                .eq("# ".chars().chain(line.chars().nth(2)))
        })
    }

    /// Whether it is this one, as it was before.
    pub(crate) fn is_older(&self, than: &NoteSummary) -> bool {
        let d = self.doc.as_ref().map(|d| &d.summary);
        d.is_some_and(|d| d.id == than.id && d.revision != than.revision)
    }

    /// Whether the last words are not kept yet.
    pub(crate) fn owes(&self) -> bool {
        self.saving.is_some() || self.doc.as_ref().is_some_and(|d| d.dirty)
    }

    /// The words that are not on their way yet, for whoever keeps them.
    pub(crate) fn take_words(&mut self) -> Option<Rope> {
        let d = self.doc.as_mut().filter(|d| d.dirty)?;
        d.dirty = false;
        Some(d.body.clone())
    }

    /// All that is in it.
    pub(crate) fn words(&self) -> Rope {
        self.doc
            .as_ref()
            .map(|d| d.body.clone())
            .unwrap_or_default()
    }

    /// The field one writes in.
    pub(crate) fn field(&self) -> Option<&Entity<TextareaState>> {
        self.doc.as_ref()?.input.as_ref().map(|(field, _)| field)
    }

    /// Whether the keyboard is in it, or in the address of one of its links.
    pub(crate) fn has_keys(&self, w: &Window, cx: &gpui::App) -> bool {
        let link = self.doc.as_ref().and_then(|d| d.linking.as_ref());
        self.field()
            .is_some_and(|f| f.focus_handle(cx).is_focused(w))
            || link.is_some_and(|(to, ..)| to.focus_handle(cx).is_focused(w))
    }

    /// Gives back what its pictures hold.
    pub(crate) fn let_go(&mut self, cx: &mut gpui::App) {
        let Some(d) = &mut self.doc else { return };
        for (_, picture) in std::mem::take(&mut d.images) {
            if let Some(image) = picture.image {
                cx.drop_image(image, None);
            }
        }
    }

    /// What it is called: its heading, or the first words there are.
    pub(crate) fn name(&self) -> Option<String> {
        let d = self.doc.as_ref()?;
        let mut lines = (0..d.body.lines_len().min(20)).map(|row| d.line(row));
        lines.find_map(|line| {
            let mark = words::lead(&line).mark.len();
            let words = words::Words::read(&line[mark..], |_| None);
            let words = words.text().trim();
            (!words.is_empty()).then(|| words.to_owned())
        })
    }

    pub(crate) fn summary(&self) -> Option<&NoteSummary> {
        self.doc.as_ref().map(|d| &d.summary)
    }

    /// Where its links lead.
    pub(crate) fn links(&self) -> Vec<String> {
        let mut links = Vec::new();
        let Some(d) = &self.doc else { return links };
        for row in 0..d.body.lines_len() {
            // A picture is a very long line and leads nowhere.
            if d.body.line_len(row) > 4096 {
                continue;
            }
            let line = d.line(row);
            let parts = line.split(['(', '<']).skip(1);
            let parts = parts.filter_map(|part| part.split([')', '>', ' ']).next());
            let leads = |part: &&str| part.starts_with("page:") || part.starts_with("http");
            links.extend(parts.filter(leads).map(str::to_owned));
        }
        links
    }

    /// Nobody has written in it yet since it was opened.
    pub(crate) fn is_untouched(&self) -> bool {
        let new = |d: &Document| d.input.is_none() && d.row == 0 && d.caret == 0;
        self.doc.as_ref().is_none_or(new)
    }

    pub(crate) fn is_composing(&self, cx: &gpui::App) -> bool {
        let field = self.doc.as_ref().and_then(|d| d.input.as_ref());
        field.is_some_and(|(field, _)| field.read(cx).is_composing())
    }

    pub(crate) fn rows(&self) -> usize {
        self.doc.as_ref().map_or(0, |d| d.body.lines_len())
    }

    /// The caret goes to the end of the last line, and under a heading that
    /// has nothing below it yet.
    pub(crate) fn goes_to_its_end(&mut self) {
        let alone = self.begins_with_name() && self.rows() == 1;
        let Some(d) = &mut self.doc else { return };
        if alone && !d.line(0)[2..].trim().is_empty() {
            let (end, dirty) = (d.body.len(), d.dirty);
            d.put(end..end, "\n");
            d.dirty = dirty;
        }
        d.row = d.body.lines_len() - 1;
        d.caret = usize::MAX;
        d.writing.cell = d.writing.cell.and(Some(usize::MAX));
    }

    /// How high its lines are with the room below them, once they were drawn.
    /// One that wasn't measured lies further down than there is room.
    pub(crate) fn high(list: &ListState) -> Option<gpui::Pixels> {
        let seen = list.viewport_bounds();
        if seen.size.height <= gpui::Pixels::ZERO {
            return None;
        }
        let last = list.bounds_for_item(list.item_count().checked_sub(1)?);
        Some(last.map_or(gpui::Pixels::MAX, |last| {
            last.bottom() - seen.top() - list.scroll_px_offset_for_scrollbar().y
        }))
    }

    /// Where its last line and the room below it end in the window.
    pub(crate) fn end(&self) -> Option<gpui::Pixels> {
        let list = &self.doc.as_ref()?.list;
        let last = list.bounds_for_item(list.item_count().checked_sub(1)?)?;
        Some(last.bottom())
    }

    pub(crate) fn list(&self) -> Option<ListState> {
        self.doc.as_ref().map(|d| d.list.clone())
    }

    /// Somebody writes in it.
    pub(crate) fn is_written_in(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.input.is_some())
    }

    pub(crate) fn open(&mut self, record: NoteRecord) {
        *self = Self {
            doc: Some(Document::new(record)),
            ..Self::default()
        };
    }

    /// Words to read that are nobody's note. When they go on, what is read
    /// stays where it is.
    pub(crate) fn read(&mut self, words: &str) {
        let fixed = |d: &&mut Document| !d.summary.editable;
        if self.doc.as_mut().filter(fixed).is_none() {
            self.blank();
        }
        let Some(d) = &mut self.doc else { return };
        d.summary.editable = false;
        let same = d.body.to_string();
        let same = same.bytes().zip(words.bytes()).take_while(|(a, b)| a == b);
        let mut from = same.count();
        while !words.is_char_boundary(from) {
            from -= 1;
        }
        if from < d.body.len() || from < words.len() {
            d.put(from..d.body.len(), &words[from..]);
            d.dirty = false;
            d.list.remeasure();
        }
    }

    /// The same note as it is now. Whether it had changed; what is written
    /// here and not kept yet is never replaced by it.
    pub(crate) fn renew(&mut self, record: NoteRecord, cx: &gpui::App) -> bool {
        let owes = self.owes();
        let Some(d) = &mut self.doc else { return false };
        if owes || d.summary.id != record.summary.id {
            return false;
        }
        if d.body == record.markdown.as_str() {
            d.summary = record.summary;
            return false;
        }
        let input = d.input.as_ref();
        let caret = input.map_or(d.caret, |(input, _)| input.read(cx).cursor());
        let row = d.row;
        *d = Document::new(record);
        d.row = row.min(d.body.lines_len() - 1);
        d.caret = caret;
        true
    }

    /// Lets go of the field, and remembers where one wrote. A window that
    /// closes takes the field with it, not the note.
    pub(crate) fn put_down(&mut self, cx: &gpui::App) {
        let Some(d) = &mut self.doc else { return };
        if let Some((input, _)) = d.input.take() {
            d.caret = input.read(cx).cursor();
            // Its line has the words now that the field had.
            d.prose.remove(&d.row);
            d.places.borrow_mut().remove(&d.row);
        }
        (d.anchor, d.press, d.linking) = (None, None, None);
    }

    /// A new note that begins with this heading, the caret under it.
    pub(crate) fn begin(&mut self, heading: &str) {
        let heading = heading.trim();
        self.begin_with(&if heading.is_empty() {
            String::new()
        } else {
            format!("# {heading}\n")
        });
    }

    /// A new note with this in it, the caret behind it.
    pub(crate) fn begin_with(&mut self, body: &str) {
        *self = Self::default();
        self.blank();
        if let Some(d) = self.doc.as_mut().filter(|_| !body.is_empty()) {
            d.change(0..0, body, false);
            d.undo.clear();
            d.row = d.body.lines_len() - 1;
            d.caret = d.body.line_len(d.row);
        }
    }

    /// Words that have no file here.
    pub(crate) fn unfiled() -> NoteSummary {
        NoteSummary {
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
            glance: Default::default(),
        }
    }

    /// A new note. It becomes a file with its first word, so one that nobody
    /// writes in leaves nothing behind.
    pub(crate) fn blank(&mut self) {
        self.copy = false;
        self.error = None;
        self.doc = Some(Document::new(NoteRecord {
            summary: Self::unfiled(),
            markdown: String::new(),
        }));
    }

    /// The same as a note of its own, for when nothing can be waited for.
    pub(crate) fn draft(&self) -> Option<Book> {
        let body = self.doc.as_ref().filter(|d| d.dirty)?.body.clone();
        Some(Book::Draft(Box::new(move || command(body.to_string()))))
    }

    /// What is written and not kept yet, with the save it follows: that one
    /// says what it is written over.
    pub(crate) fn finish(&mut self) -> Option<Unsaved> {
        let b = self;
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
        Some(Unsaved {
            previous: previous.boxed(),
            dirty,
            body,
        })
    }
}

pub(super) fn clean(source: &str) -> String {
    source.replace("\r\n","\n").replace('\r',"\n").chars().filter(|c|matches!(c,'\n'|'\t')||!c.is_control()&&!matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'|'\u{feff}')).collect()
}

/// A new note with this in it.
pub(super) fn command(text: String) -> Call {
    Call::Create {
        request_id: ResourceId::generate().to_string(),
        markdown: text,
    }
}

pub(super) fn literal(line: &str) -> String {
    let mut out = String::new();
    for c in line.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\')
        }
        out.push(c)
    }
    out
}

/// A mention of something, as it is offered.
pub(crate) fn piece(label: &str, kind: &'static str, id: &str) -> Offer {
    let title = literal(label);
    let mark = if kind == "image" { "!" } else { "" };
    let source = format!("{mark}[{title}]({kind}:{id}) ");
    (SharedString::from(label.to_owned()), kind, source)
}

/// What can be put in at the caret: its name, its kind and what is written.
pub(crate) type Offer = (SharedString, &'static str, String);

/// Keeping the note, and what goes into it besides words.
pub(crate) trait Keeps: Desk {
    fn save_note(&mut self, cx: &mut Context<Self>) {
        if self.keeps_words(cx) {
            return;
        }
        let b = self.note_mut();
        if b.saving.is_some() || b.conflict.is_some() {
            return;
        }
        let Some(d) = b.doc.as_mut().filter(|d| d.dirty) else {
            return;
        };
        d.dirty = false;
        let body = d.body.clone();
        let id = d.summary.id.clone();
        let base_revision = d.summary.revision.clone();
        let copy = b.copy || id.is_empty();
        let write = self.book(Book::Draft(Box::new(move || {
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
        let write = write.shared();
        self.wait_for(write, copy, cx)
    }

    /// Something is on its way to its file: what comes back says how the next
    /// words are kept. `new` where it had no file before.
    fn wait_for(&mut self, write: Shared<Kept>, new: bool, cx: &mut Context<Self>) {
        let b = self.note_mut();
        b.receipt = Some(write.clone());
        b.saving = Some(cx.spawn(async move |weak, cx| {
            let answer = write.await;
            let _ = weak.update(cx, |s, cx| {
                let b = s.note_mut();
                b.saving = None;
                b.receipt = None;
                let Some(d) = &mut b.doc else { return };
                match answer {
                    Ok(Reply::Applied { summary, .. }) => {
                        b.error = None;
                        b.copy = false;
                        let again = d.dirty;
                        d.summary = summary.clone();
                        s.saved(summary.clone(), new, cx);
                        cx.set_global(Written(summary));
                        if again {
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

    /// Puts the caret where it was when the note was put down.
    fn go_on_at_caret(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.note().doc else { return };
        let (row, cell, at) = (d.row, d.writing.cell.unwrap_or(0), d.caret);
        self.write_in(row, cell, at..at, false, w, cx)
    }

    /// Leaves the address of a link as it was. Whether one was being written.
    fn leave_link(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let link = self.note_mut().doc.as_mut().and_then(|d| d.linking.take());
        let Some((_, range, _)) = link else {
            return false;
        };
        self.end_link(range, w, cx);
        true
    }

    fn drop_line(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(d) = &mut self.note_mut().doc else {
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

    /// A picture, a page or a line, that has no words to write in.
    fn stands_alone(&self, row: usize) -> bool {
        let Some(d) = &self.note().doc else {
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
            || belongs::lone_task(&start).is_some()
    }

    /// A line that is nothing but a page.
    fn lone_page(&self, line: &str) -> Option<(String, Option<p::CardId>)> {
        let line = line.trim();
        if let Some(url) = line.strip_prefix('<').and_then(|l| l.strip_suffix('>')) {
            if !p::valid_url(url) || !url.starts_with("http") {
                return None;
            }
            return Some((url.to_owned(), self.page_at(url)));
        }
        let id = line
            .strip_prefix('[')?
            .strip_suffix(')')?
            .rsplit_once("](page:")
            .and_then(|(_, id)| p::CardId::parse(id))?;
        let url = self.page_url(id)?;
        Some((url, Some(id)))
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
        let Some(d) = &self.note().doc else {
            return;
        };
        let note = d.summary.id.clone();
        let small = cx.background_executor().spawn(async move {
            use base64::Engine as _;
            let bytes = crate::media::small_jpeg(&bytes)?;
            Some(base64::engine::general_purpose::STANDARD.encode(bytes))
        });
        self.note_mut().clip = Some(cx.spawn_in(w, async move |weak, cx| {
            let small = small.await;
            let _ = weak.update_in(cx, |s, w, cx| {
                let Some(data) = small else {
                    return s.say("Couldn’t read this picture", cx);
                };
                let doc = s.note_mut().doc.as_mut();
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
                    return s.say("This note has no more room for pictures", cx);
                }
                s.paragraph(row + 2 - usize::from(bare), 0, w, cx);
                s.save_note(cx);
            });
        }));
    }

    fn step_paragraph(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let at = self.caret(cx);
        let doc = self.note_mut().doc.as_mut();
        if let Some((row, cell, at)) = doc.and_then(|d| d.step(back, at)) {
            self.write_in(row, cell, at..at, false, w, cx);
            self.save_note(cx);
        }
    }

    /// What the menu at the caret offers: kinds of lines behind a slash, or
    /// things to mention behind an @.
    fn note_offers(&self, cx: &gpui::App) -> Option<(bool, Vec<Offer>)> {
        let d = self.note().doc.as_ref()?;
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
                .map(|(name, mark)| (SharedString::from(name), "", mark.to_owned()))
                .collect();
            return (!items.is_empty()).then_some((false, items));
        }
        let before = raw.get(..at)?.strip_suffix('@')?;
        if before.ends_with(|c: char| c.is_alphanumeric()) {
            return None;
        }
        let items = self.pieces(cx);
        (!items.is_empty()).then_some((true, items))
    }

    fn slash_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((mention, mut items)) = self.note_offers(cx) else {
            return false;
        };
        let Some(d) = &mut self.note_mut().doc else {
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
        // Windows delivers the text later, in WM_CHAR. Its message time can
        // include all the work done while dispatching the original key.
        #[cfg(windows)]
        if let Some(d) = self.note_mut().doc.as_mut() {
            d.pressed = if event.keystroke.key_char.is_some() {
                TypingTime::key(cx)
            } else {
                TypingTime::Untimed
            };
        }
        // Capture listeners still run when GPUI bypasses bindings for
        // character input. Polish AltGr+Z must reach the editor as ż.
        if cfg!(windows) && event.prefer_character_input {
            return false;
        }
        let k = &event.keystroke;
        let doc = self.note().doc.as_ref();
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

    fn insert_piece(&mut self, mark: &str, w: &mut Window, cx: &mut Context<Self>) {
        let at = self.caret(cx);
        let Some(d) = &mut self.note_mut().doc else {
            return;
        };
        d.caret = at;
        let typed = d.writing.words.text().get(..at);
        if typed.is_some_and(|t| t.ends_with('@')) {
            self.insert_source(at - 1..at, mark, w, cx)
        }
    }

    /// The line becomes a task, and is called as it is from then on.
    fn make_check_task(&mut self, row: usize, title: String, cx: &mut Context<Self>) {
        let Some(d) = &self.note().doc else {
            return;
        };
        let note = d.summary.id.clone();
        let before = d.body.slice_line(row).to_string();
        let id = ResourceId::generate();
        let task = p::Task {
            id,
            title: title.clone(),
            notes: String::new(),
            due: Some(self.day()),
            due_time: None,
            deadline: None,
            repeat: None,
            project: None,
            plan: Default::default(),
            context: p::TaskContext {
                owner: p::Owner::Person,
                workspace: self.room(),
                cards: vec![],
                source: None,
                watch: None,
            },
            state: p::TaskState::Ready,
            run: false,
            review: false,
        };
        self.add_task(task, cx, move |s, saved, cx| {
            if saved
                && let Some(d) = &mut s.note_mut().doc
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
        });
    }
}

impl<T: Desk> Keeps for T {}
