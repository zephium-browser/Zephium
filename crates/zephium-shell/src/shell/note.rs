//! A note on the canvas: the same note as beside it, in the same words and the
//! same lines, and written in with the same editor. Only how near it is, and
//! who keeps it, is the canvas's own.

use std::cell::RefCell;
use std::rc::Weak;
use std::sync::Arc;

use futures_util::future::FutureExt as _;
use gpui::{
    div, Context, EventEmitter, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, Render, RenderImage, SharedString, Styled as _, Window,
};
use zephium_core::notes::{NoteRecord, NoteSummary};
use zephium_core::product as p;
use zephium_core::product::{CardId, ResourceId};
use zephium_host::product::Book;
use zephium_ui::parts::{inline::Rope, Lead};
use zephium_ui::tokens::{space, text, ActiveLook as _, Near, Step};

pub(super) mod table;

use super::places::books::{Desk, Draws as _, Kept, Known, Note, Offer};
use super::places::TaskState;

pub(super) fn note_step(source: &str) -> Step {
    if source.starts_with("# ") {
        text::heading()
    } else if source.starts_with("## ") {
        Step {
            weight: text::heading().weight,
            ..text::lead()
        }
    } else if source.starts_with("### ") {
        text::title()
    } else {
        text::reading()
    }
}

/// Nothing is said in it, not even in its heading or in its cells.
pub(super) fn is_blank(text: &str) -> bool {
    use zephium_core::notes::table::Table;
    text.trim_start_matches('#').trim().is_empty()
        || Table::whole(text).is_some_and(|kept| table::is_blank(&kept))
}

/// The room at its sides, as a part of its width.
pub(super) const MARGIN: f32 = 0.055;

pub struct NoteView {
    note: Note,
    /// It is a table, and nothing of the note itself is drawn.
    sheet: Option<table::Sheet>,
    /// How near the canvas was when it was last drawn.
    near: Near,
    /// Somebody writes in it, and did so when it was last drawn.
    writes: bool,
    /// Something was written since it was last drawn.
    typed: bool,
    /// Its words had room before that.
    fits: bool,
    /// It lies where all of it is to be read, and not only how it begins.
    pub whole: bool,
    /// The names and pictures of what lies around it.
    board: Weak<RefCell<super::Board>>,
    _gone: gpui::Subscription,
}

/// The note's text changed.
pub struct Edited(pub Rope);

/// What was written needs a card this high, as large as it is drawn.
pub struct Grown(pub Pixels);

/// What somebody wants of it that the note can't do by itself.
pub enum Wants {
    /// To go where one of its links leads.
    Follow(String),
    Tick(ResourceId, bool),
    Say(&'static str),
}

impl EventEmitter<Edited> for NoteView {}
impl EventEmitter<Grown> for NoteView {}
impl EventEmitter<Wants> for NoteView {}
impl EventEmitter<table::Needs> for NoteView {}

impl NoteView {
    pub fn new(
        text: SharedString,
        board: Weak<RefCell<super::Board>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut note = Note::default();
        note.open(NoteRecord {
            summary: NoteSummary {
                editable: true,
                ..Note::unfiled()
            },
            markdown: text.to_string(),
        });
        Self {
            note,
            sheet: table::Sheet::of(&text, cx),
            near: Near::HERE,
            writes: false,
            typed: false,
            fits: false,
            whole: false,
            board,
            _gone: cx.on_release(|this, cx| this.note.let_go(cx)),
        }
    }

    /// What is kept of it.
    pub fn text(&self) -> Rope {
        match &self.sheet {
            Some(sheet) => sheet.words(),
            None => self.note.words(),
        }
    }

    pub fn is_table(&self) -> bool {
        self.sheet.is_some()
    }

    /// Takes what somebody else wrote without letting go of what is written
    /// here. Only a table can.
    pub fn take(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let sheet = self.sheet.as_mut();
        let took = sheet.is_some_and(|sheet| sheet.take(words, window, cx));
        if took {
            cx.notify();
        }
        took
    }

    pub fn is_empty(&self) -> bool {
        if let Some(sheet) = &self.sheet {
            return sheet.is_blank();
        }
        let text = self.text();
        text.len() < 64 && is_blank(&text.to_string())
    }

    /// The field somebody writes in.
    pub(super) fn field(
        &self,
        window: &Window,
        cx: &gpui::App,
    ) -> Option<gpui::Entity<gpui_component::input::TextareaState>> {
        let field = self.note.field()?;
        self.note.has_keys(window, cx).then(|| field.clone())
    }

    /// Whether the keyboard is in it.
    pub fn is_written(&self, window: &Window, cx: &gpui::App) -> bool {
        match &self.sheet {
            Some(sheet) => sheet.has_keys(window, cx),
            None => self.note.has_keys(window, cx),
        }
    }

    /// Goes on where its words end, or in the table.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.is_some() {
            return self.write_sheet(window, cx);
        }
        self.note.goes_to_its_end();
        self.go_on(window, cx);
    }

    /// Where what is typed while the note was only selected goes on.
    pub(super) fn writing(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<super::typing::Lands> {
        if self.sheet.is_some() {
            return self.type_in_sheet(window, cx);
        }
        self.focus(window, cx);
        self.note.field().cloned().map(super::typing::Lands::Lines)
    }

    /// Puts words into it, as a person at its end.
    #[cfg(test)]
    pub fn write(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        if let Some(field) = self.note.field().cloned() {
            field.update(cx, |field, cx| field.insert(text, window, cx));
        }
    }

    /// A line is always free under the words, so the card is taller before
    /// they would have to scroll. One that was too small for them already is
    /// as small as somebody wanted it.
    fn measure(&mut self, whole: Pixels, cx: &mut Context<Self>) {
        let Some(list) = self.note.list() else { return };
        let Some(high) = Note::high(&list) else {
            return;
        };
        let room = list.viewport_bounds().size.height;
        if !std::mem::take(&mut self.typed) {
            self.fits = high - self.room_below() <= room;
        } else if self.fits && high > room {
            cx.emit(Grown(whole - room + high));
        }
    }

    /// The lines of it to read, as many as can be seen.
    fn leaf(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let rows = if self.whole { 256 } else { 16 };
        let lines = self.note.rows();
        // A column wraps between lines. Only its first one is inside the card,
        // so a part of a last line never stands at the edge.
        let mut leaf = div()
            .size_full()
            .flex()
            .flex_wrap()
            .flex_col()
            .overflow_hidden();
        for row in 0..lines.min(rows) {
            let line = self.book_row(row, window, cx);
            leaf = leaf.child(div().w_full().flex_none().child(line));
        }
        leaf
    }

    /// The same lines to write in. A press below the last goes on there.
    fn editor(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let list = self.note.list();
        div()
            .size_full()
            .children(self.note_lines(Pixels::ZERO, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, press: &gpui::MouseDownEvent, window, cx| {
                    if this.note.end().is_some_and(|end| press.position.y >= end) {
                        // The press itself would take the keys away again.
                        window.prevent_default();
                        this.write_on(window, cx);
                    }
                    cx.stop_propagation();
                }),
            )
            // While there is more of it, the wheel moves the words.
            .on_scroll(move |_, _, cx| {
                let more = list.as_ref().map(|l| l.max_offset_for_scrollbar().y);
                if more.is_some_and(|more| more > Pixels::ZERO) {
                    cx.stop_propagation();
                }
            })
    }

    /// Asks the workspace for something, where it is still there.
    fn shell(&self) -> Option<gpui::Entity<super::Shell>> {
        self.board.upgrade()?.try_borrow().ok()?.shell.upgrade()
    }

    fn on_board<T>(&self, read: impl FnOnce(&super::Board) -> Option<T>) -> Option<T> {
        let board = self.board.upgrade()?;
        let board = board.try_borrow().ok()?;
        read(&board)
    }
}

impl Desk for NoteView {
    fn note(&self) -> &Note {
        &self.note
    }
    fn note_mut(&mut self) -> &mut Note {
        &mut self.note
    }
    // The workspace keeps it, with everything else that changes there.
    fn book(&self, _: Book) -> Kept {
        std::future::ready(Err(p::Error::Unavailable)).boxed()
    }
    fn keeps_words(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(words) = self.note.take_words() {
            self.typed = true;
            cx.emit(Edited(words));
        }
        true
    }
    fn saved(&mut self, _: NoteSummary, _: bool, _: &mut Context<Self>) {}
    fn try_again(&mut self, _: &mut Window, _: &mut Context<Self>) {}
    fn say(&mut self, words: &'static str, cx: &mut Context<Self>) {
        cx.emit(Wants::Say(words));
    }
    fn near(&self) -> Near {
        self.near
    }
    fn wide(&self) -> Pixels {
        Pixels::MAX
    }
    fn held(&self) -> Option<usize> {
        (!self.writes).then_some(if self.whole { 64 } else { 4 })
    }
    fn room_below(&self) -> Pixels {
        self.near.of(text::reading().line)
    }
    fn still(&self) -> bool {
        self.on_board(|board| Some(board.reduce_motion))
            .unwrap_or(true)
    }
    fn day(&self) -> zephium_core::tasks::Date {
        super::over::today()
    }
    // Who adds the task says where, see `add_task`.
    fn room(&self) -> Option<p::WorkspaceId> {
        None
    }
    fn page_name(&self, url: &str) -> Option<SharedString> {
        let id = CardId::parse(url.strip_prefix("page:")?)?;
        self.on_board(|board| {
            let title = &board.faces.get(&id)?.title;
            (!title.is_empty()).then(|| title.clone())
        })
    }
    fn page_url(&self, card: CardId) -> Option<String> {
        self.on_board(|board| board.faces.get(&card)?.url.clone())
    }
    fn page_at(&self, url: &str) -> Option<CardId> {
        self.on_board(|board| {
            let mut faces = board.faces.iter();
            faces
                .find(|(_, face)| face.url.as_deref() == Some(url))
                .map(|(id, _)| *id)
        })
    }
    fn known(&self, url: &str, card: Option<CardId>) -> Known {
        self.on_board(|board| Some(board.known(url, card)))
            .unwrap_or_default()
    }
    fn lead(&self, url: &str, name: &str) -> Lead {
        let site = crate::media::site(url);
        let icon = self.on_board(|board| board.site_icon(site.as_deref()?));
        match icon {
            Some(icon) => Lead::Picture(icon),
            None => Lead::Letter(site.unwrap_or_else(|| name.to_owned()).into()),
        }
    }
    fn picture(&self, card: CardId) -> Option<Arc<RenderImage>> {
        self.on_board(|board| board.media.picture(card))
    }
    fn task(&self, id: ResourceId, cx: &gpui::App) -> Option<TaskState> {
        Desk::task(self.shell()?.read(cx), id, cx)
    }
    fn tick(&mut self, id: ResourceId, done: bool, cx: &mut Context<Self>) {
        cx.emit(Wants::Tick(id, done));
    }
    fn add_task(
        &mut self,
        mut task: p::Task,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
    ) {
        let Some(shell) = self.shell() else { return };
        let this = cx.weak_entity();
        shell.update(cx, |shell, cx| {
            (task.due, task.context.workspace) = (Some(Desk::day(shell)), Desk::room(shell));
            shell.add_task(task, cx, move |_, saved, cx| {
                let _ = this.update(cx, |this, cx| then(this, saved, cx));
            });
        });
    }
    fn follow(&mut self, target: &str, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(Wants::Follow(target.to_owned()));
    }
    fn pieces(&self, cx: &gpui::App) -> Vec<Offer> {
        self.shell()
            .map_or_else(Vec::new, |shell| shell.read(cx).pieces(cx))
    }
}

impl Render for NoteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        self.writes = self.is_written(window, cx);
        if !self.writes {
            // Its words stand where they stood, without a field among them.
            self.note.put_down(cx);
        }
        // The canvas gives the size of its text, which says how near it is.
        let body = text::body();
        let size = window.text_style().font_size.to_pixels(window.rem_size());
        let near = Near(size / body.size);
        if near != self.near {
            self.near = near;
            if let Some(list) = self.note.list() {
                list.remeasure();
            }
        }
        if let Some(sheet) = self.sheet(near, window, cx) {
            return sheet;
        }
        let note = div()
            .id("note")
            .size_full()
            // A wide sheet has wider margins.
            .px(gpui::relative(MARGIN))
            .pt(gpui::relative(MARGIN))
            .pb(near.of(space::s16()))
            .line_height(near.of(body.line))
            .text_color(look.ink.primary);
        if self.writes {
            let this = cx.weak_entity();
            let measure = gpui::canvas(
                |_, _, _| (),
                move |at, _, _, cx| {
                    let _ = this.update(cx, |this, cx| this.measure(at.size.height, cx));
                },
            );
            return note
                .relative()
                .child(self.editor(cx))
                .child(measure.absolute().inset_0().size_full())
                .into_any_element();
        }
        if self.is_empty() {
            return note
                .text_color(look.ink.tertiary)
                .child("Empty note")
                .into_any_element();
        }
        note.child(self.leaf(window, cx)).into_any_element()
    }
}
