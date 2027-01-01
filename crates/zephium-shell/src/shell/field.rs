//! The field: type an address or words, or find a card, workspace or app.

mod against;
mod draw;
pub(in crate::shell) mod extra;
mod find;
mod glance;
mod local;
pub(super) mod models;
pub(super) use models::level;
mod quick;
mod room;
mod sites;

use std::collections::VecDeque;
use std::ops::Range;

use gpui::{
    AppContext as _, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, SharedString,
    Subscription, Window,
};
use gpui_component::input::{InputEvent, TextareaState};
use zephium_core::product::{FieldPlace, MAX_FIELD_DRAFTS};
use zephium_ui::movement::{Opening, Spring};
use zephium_ui::parts::field::under::Glances;
use zephium_ui::parts::Lead;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::motion;

use super::connect::agent::{Whose, With};
use super::search::Mode;
use super::typing::Lands;
use super::{Place, SearchAsked, Shell};
use crate::model::{CardId, CardKind, Origin, ResourceId, WorkspaceId};

pub use zephium_host::contract::civil;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// Opens a new card.
    New,
    /// Goes somewhere else in this page.
    Page(CardId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Reopen(CardId, i64),
    Browser(&'static str),
    Task(String),
    Notebook(ResourceId),
    Focus(u16),
    Go(String),
    Site(String),
    /// What the search engine itself says about the words.
    Engine(String),
    Copy(Box<zephium_search::Quick>),
    Search {
        url: String,
        words: String,
    },
    Card(CardId),
    /// Puts an answer that is here beside another one.
    Beside(CardId),
    /// A page open in another workspace.
    Away(WorkspaceId, CardId),
    Workspace(WorkspaceId),
    App(ResourceId),
    Note(String),
    Workflow(ResourceId),
    Calendar,
    Morning,
    MorningPage(CardId),
    MorningAddress(String),
    Record,
    Talk,
    Agent(String),
    /// Something is handed to an agent that works on files.
    Hand(super::sessions::Handed),
}

/// One thing Return or a press does.
pub struct Row {
    pub pick: Pick,
    lead: Lead,
    name: SharedString,
    /// The words it is about, or its address.
    detail: SharedString,
    /// How the person knows it.
    tag: Option<SharedString>,
}

/// What was typed and not sent, with where the caret and selection were.
#[derive(Clone, Debug, PartialEq)]
struct Draft {
    text: String,
    selection: Range<usize>,
    reversed: bool,
}

/// The most lines of a question that are seen at once.
const LINES: usize = 8;

pub struct FieldState {
    pub input: Entity<TextareaState>,
    pub target: Target,
    pub rows: Vec<Row>,
    reader: Option<(
        zephium_search::ProfileId,
        u64,
        std::rc::Rc<zephium_find::words::Reader>,
    )>,
    notes: Option<gpui::Task<()>>,
    pub(super) suggestions: Option<gpui::Task<()>>,
    /// What the last amount of money typed here comes to.
    pub(super) rate: Option<(String, zephium_search::InstantAnswer)>,
    pub highlight: usize,
    /// The keyboard chose the row, not the pointer.
    pub by_keys: bool,
    /// What the words would do with the switch the other way.
    other: Option<Pick>,
    /// The offer of an empty workspace that the keyboard or pointer is on.
    pub tile: Option<usize>,
    /// The person is in the field. A menu of it may have the keyboard.
    pub open: bool,
    /// It is closed and has the keyboard: the first letter opens it.
    waits: bool,
    /// A new workspace is on its way. What is typed until it is there is
    /// meant for it, and not for the one that is still shown.
    begins: Option<WorkspaceId>,
    /// The search mode chosen with Tab, over the one the words suggest.
    pub mode: Option<Mode>,
    /// Searching or the agent, when chosen over what the words suggest.
    pub agent: Option<bool>,
    /// The suggestions put away with Escape, the words kept.
    pub folded: bool,
    /// How far the field is open.
    opening: Opening,
    /// How far the two one can turn to are out under it while it is closed.
    out: Option<Opening>,
    /// The pointer is at the field, and whether it has been for long enough
    /// to mean it.
    pub(super) near: bool,
    pub(super) meant: bool,
    turns: Option<gpui::Task<()>>,
    /// What is under the line: how far it has come, how high it is, what it is
    /// and how much of that is seen.
    under: Opening,
    under_tall: Spring,
    /// How much higher than one line its words are, as they were laid out, and
    /// how far it has followed them.
    grown: std::rc::Rc<std::cell::Cell<gpui::Pixels>>,
    tall: Spring,
    shows: draw::Shows,
    came: Opening,
    /// The window's material over a page it opens on, once there was one.
    #[cfg(target_os = "macos")]
    veil: Option<Option<zephium_page_surface::Veil>>,
    #[cfg(windows)]
    pub(super) frame: Option<zephium_page_surface::MaterialCard>,
    /// The one site the words go to.
    site: Option<String>,
    /// What the service adds to this one search.
    extra: Option<zephium_search::Extra>,
    /// The word that chose the site or the source, as it was typed.
    typed_for: Option<String>,
    /// What the service offers, as it said last.
    pub(super) offers: Option<zephium_search::Offers>,
    pub(super) offers_at: Option<std::time::Instant>,
    offering: Option<gpui::Task<()>>,
    /// The page the words were for before they were turned to the agent.
    turned: Option<CardId>,
    /// The page in front does not come along with the question.
    alone: bool,
    /// The answer that what is found is to stand beside.
    against: Option<CardId>,
    pub(super) models: models::Choice,
    /// What the question is about.
    pub(super) attached: Vec<CardId>,
    /// The place at a glance that the keys or the pointer are on.
    glance: Option<usize>,
    /// How many of them had room.
    glances: std::cell::Cell<usize>,
    /// Holds everything in the field, its menus too.
    within: FocusHandle,
    /// Where the words in the input were typed.
    at: Option<FieldPlace>,
    /// Words typed elsewhere and not sent, by where they were typed.
    drafts: VecDeque<(FieldPlace, Draft)>,
    /// Words sent to the agent, cleared once the run is accepted.
    pub(super) pending: Option<(FieldPlace, String)>,
    /// The open page's address as the field was given it: not a draft.
    address: Option<String>,
}

impl FieldState {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>, subs: &mut Vec<Subscription>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, LINES)
                .submit_on_enter(true)
                .soft_wrap(false)
                .placeholder("")
        });
        subs.push(cx.subscribe_in(&input, window, Shell::field_event));
        let models = models::Choice::new(window, cx, subs);
        Self {
            input,
            target: Target::New,
            rows: Vec::new(),
            reader: None,
            notes: None,
            suggestions: None,
            rate: None,
            highlight: 0,
            by_keys: false,
            other: None,
            tile: None,
            open: false,
            waits: false,
            begins: None,
            mode: None,
            agent: None,
            folded: false,
            opening: Opening::field(),
            out: None,
            near: false,
            meant: false,
            turns: None,
            under: Opening::field(),
            under_tall: Spring::at(0., motion::open()),
            grown: Default::default(),
            tall: Spring::at(0., motion::open()),
            shows: draw::Shows::Nothing,
            came: Opening::new(motion::fold(), motion::fold()).opened(),
            #[cfg(target_os = "macos")]
            veil: None,
            #[cfg(windows)]
            frame: None,
            site: None,
            extra: None,
            typed_for: None,
            offers: None,
            offers_at: None,
            offering: None,
            turned: None,
            alone: false,
            against: None,
            models,
            attached: Vec::new(),
            glance: None,
            glances: std::cell::Cell::new(Glances::MANY),
            within: cx.focus_handle(),
            at: None,
            drafts: VecDeque::new(),
            pending: None,
            address: None,
        }
    }

    pub(super) fn restore(&mut self, drafts: Vec<(FieldPlace, String)>) {
        for (place, text) in drafts {
            let end = text.len();
            self.drafts.push_back((
                place,
                Draft {
                    text,
                    selection: end..end,
                    reversed: false,
                },
            ));
        }
    }

    fn take(&mut self, at: FieldPlace) -> Option<Draft> {
        let i = self.drafts.iter().position(|v| v.0 == at)?;
        self.drafts.remove(i).map(|v| v.1)
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut gpui::App) {
        // Only the open field has an editor to take the keys.
        self.open = true;
        self.waits = false;
        self.models.open = false;
        self.folded = false;
        self.input.update(cx, |s, cx| s.focus(window, cx));
    }

    /// Has the keyboard without opening over what lies there.
    fn wait(&mut self, window: &mut Window, cx: &mut gpui::App) {
        self.waits = true;
        self.input.update(cx, |s, cx| s.focus(window, cx));
    }

    pub fn focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    pub fn text(&self, cx: &gpui::App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Puts the field away. What was typed stays, as the draft of where it
    /// was typed; an open page's own address is not a draft.
    pub fn close(&mut self, _: &mut Window, _: &mut gpui::App) {
        // What it found is drawn until it has closed.
        self.notes = None;
        self.suggestions = None;
        self.reader = None;
        self.open = false;
        self.tile = None;
        self.folded = false;
        self.models.open = false;
    }

    /// What was chosen for one use of it. It is drawn until the field has
    /// closed, and is gone when it opens again.
    fn anew(&mut self) {
        self.highlight = 0;
        self.glance = None;
        self.mode = None;
        self.agent = None;
        self.site = None;
        self.extra = None;
        self.typed_for = None;
        self.turned = None;
        self.alone = false;
        self.against = None;
        self.attached.clear();
    }

    /// Empties the field: the words were sent, or the person cleared them.
    pub fn clear(&mut self, window: &mut Window, cx: &mut gpui::App) {
        if let Some(at) = self.at {
            self.take(at);
        }
        if !self.text(cx).is_empty() {
            self.input.update(cx, |s, cx| s.set_value("", window, cx));
        }
    }

    fn draft(&self, cx: &gpui::App) -> Option<Draft> {
        let s = self.input.read(cx);
        let text = s.value().to_string();
        (!text.is_empty()).then(|| Draft {
            text,
            selection: s.selected_range(),
            reversed: s.is_selection_reversed(),
        })
    }

    /// Whether the words are the person's, not the page address put there.
    fn typed(&self, cx: &gpui::App) -> bool {
        let text = self.text(cx);
        !text.is_empty() && Some(&text) != self.address.as_ref()
    }

    /// Moves the input to the draft of `at`, keeping the one it held.
    fn move_to(&mut self, at: FieldPlace, window: &mut Window, cx: &mut gpui::App) {
        if Some(at) == self.at {
            return;
        }
        let mut kept = self
            .draft(cx)
            .filter(|d| Some(&d.text) != self.address.as_ref());
        self.address = None;
        let begins = self.begins.take_if(|old| *old != at.workspace);
        let carried = begins.filter(|_| self.open).and_then(|_| kept.take());
        if let Some(previous) = self.at.replace(at) {
            self.take(previous);
            if let Some(d) = kept {
                self.drafts.push_front((previous, d));
                self.drafts.truncate(MAX_FIELD_DRAFTS);
            }
        }
        let next = carried.or_else(|| self.take(at));
        self.suggestions = None;
        self.rows.clear();
        self.highlight = 0;
        self.folded = false;
        self.input.update(cx, |s, cx| match next {
            Some(d) => {
                s.set_value(d.text, window, cx);
                s.set_selected_range_with_direction(d.selection, d.reversed, cx);
            }
            None => {
                if !s.value().is_empty() {
                    s.set_value("", window, cx)
                }
            }
        });
    }

    /// The words were accepted where they were typed: they are no longer a
    /// draft there.
    fn forget(
        &mut self,
        at: FieldPlace,
        words: &str,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> bool {
        if self.at == Some(at) {
            if self.text(cx) == words {
                self.clear(window, cx);
                return true;
            }
        } else if self
            .drafts
            .iter()
            .any(|(place, d)| *place == at && d.text == words)
        {
            self.take(at);
            return true;
        }
        false
    }
}

impl Shell {
    /// Does what Return in the field does: takes the highlighted row.
    pub fn accept_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.field.folded {
            self.field.folded = false;
            cx.notify();
            return;
        }
        if let Some(at) = self.field.glance.filter(|_| self.glancing(cx))
            && let Some(id) = self.glances().get(at).copied()
        {
            return self.pick(Pick::Card(id), window, cx);
        }
        let pick = self
            .field
            .rows
            .get(self.field.highlight)
            .map(|r| r.pick.clone());
        if let Some(pick) = pick {
            self.pick(pick, window, cx);
        }
    }

    pub(super) fn field_event(
        &mut self,
        _: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.field.waits = false;
                self.one_line(window, cx);
                self.site_typed(window, cx);
                self.save_field(cx);
                self.field.folded = false;
                self.field.open |= self.field.focused(window, cx);
                self.suggest(cx);
                self.suggest_web(window, cx);
            }
            // Cmd/Ctrl+Return gives the words to the agent.
            InputEvent::PressEnter {
                secondary: true, ..
            } => {
                let rows = self.field.rows.iter().map(|r| &r.pick);
                let ask = rows
                    .chain(&self.field.other)
                    .find(|pick| matches!(pick, Pick::Agent(_)))
                    .cloned();
                match ask {
                    Some(pick) => self.pick(pick, window, cx),
                    None => self.accept_field(window, cx),
                }
            }
            InputEvent::PressEnter { .. } => self.accept_field(window, cx),
            InputEvent::Blur => {
                // It still has the keyboard when only the window lost it.
                self.field.waits &= self.field.focused(window, cx);
                self.field.suggestions = None;
                self.left_field(window, cx);
            }
            InputEvent::Focus if self.field.waits => {}
            InputEvent::Focus => {
                self.field.folded = false;
                self.field.open = true;
                self.suggest(cx);
            }
        }
    }

    /// What is searched for or opened is one line, whatever was pasted.
    fn one_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.field.text(cx);
        if self.agent_first() || !words.contains('\n') {
            return;
        }
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        let end = words.len();
        self.field.input.update(cx, |s, cx| {
            s.set_value(words, window, cx);
            s.set_selected_range_with_direction(end..end, false, cx);
        });
    }

    fn save_field(&self, cx: &gpui::App) {
        if let Some(place) = self.field.at {
            let text = self.field.text(cx);
            let body = if Some(&text) == self.field.address.as_ref() {
                String::new()
            } else {
                text
            };
            self.enqueue(crate::model::Ask::Draft(place, body));
        }
    }

    pub(super) fn accepted_creation(
        &mut self,
        place: FieldPlace,
        text: &str,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        self.field.forget(place, text, window, cx);
    }

    fn sent_field(&mut self, at: FieldPlace, words: &str, window: &mut Window, cx: &mut gpui::App) {
        if self.field.forget(at, words, window, cx) {
            self.enqueue(crate::model::Ask::Draft(at, String::new()));
        }
    }

    /// Where words typed in the field now belong.
    fn field_place(&self) -> Option<FieldPlace> {
        let workspace = self.workspace()?;
        let page = match (self.place, self.field.target) {
            (Place::Canvas, _) | (_, Target::New) => None,
            (_, Target::Page(id)) => Some(id),
        };
        Some(FieldPlace { workspace, page })
    }

    /// Keeps the field's words with the place they were typed in: leaving a
    /// workspace or page keeps them there, coming back brings them back.
    pub(super) fn sync_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = self.field_place() {
            self.field.move_to(at, window, cx);
        }
    }

    /// Cmd/Ctrl+L: the field, for the open page's address or a new card.
    pub(super) fn edit_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.open_page_id() {
            let waiting = self.pages.borrow().waiting_beside() == Some(id);
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
            let url = self
                .page_state(id)
                .map(|i| i.url.clone())
                // An extension's own address says nothing to a person.
                .filter(|url| zephium_core::navigation::extension_page(url).is_none())
                .unwrap_or_default();
            self.recall();
            if !self.field.open {
                self.field.anew();
                self.read_offers(cx);
            }
            self.field.target = Target::Page(id);
            self.field.open = true;
            self.sync_field(window, cx);
            let draft = self.field.typed(cx);
            if !draft {
                self.field.address = Some(url.clone());
            }
            self.field.input.update(cx, |s, cx| {
                if !draft {
                    s.set_value(url, window, cx);
                    s.select_all(window, cx);
                }
                s.focus(window, cx);
            });
            // The address editor is part of this side. Give the page its
            // turn only after the editor closes and no other focus intervened.
            if waiting {
                self.pages.borrow_mut().focus_beside(id, window, cx);
            }
        } else {
            self.new_field(window, cx);
        }
        self.suggest(cx);
    }

    /// Cmd/Ctrl+T: the field, for a new card. Words typed for a new card and
    /// not sent are still there.
    pub(super) fn new_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.front_card() {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        }
        self.recall();
        if !self.field.open {
            self.field.anew();
            self.read_offers(cx);
        }
        self.field.target = Target::New;
        self.field.open = true;
        self.sync_field(window, cx);
        self.field.focus(window, cx);
        self.suggest(cx);
    }

    /// The field for a question about something that lies here. The words it
    /// came from are marked: typing asks something else, Return asks them.
    pub(super) fn ask_about(
        &mut self,
        card: CardId,
        words: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.store.link.private {
            return;
        }
        self.new_field(window, cx);
        self.field.attached = vec![card];
        self.turn_agent(true, window, cx);
        self.write_in_field(words, window, cx);
        self.field
            .input
            .update(cx, |s, cx| s.select_all(window, cx));
    }

    /// Puts words in the open field, as if they were typed there.
    pub(super) fn write_in_field(
        &mut self,
        words: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field
            .input
            .update(cx, |s, cx| s.set_value(words.to_owned(), window, cx));
        self.suggest(cx);
    }

    /// From here on what is typed belongs to the workspace that is coming.
    pub(super) fn field_for_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.field.open {
            self.field.close(window, cx);
        }
        self.focus_canvas(window, cx);
        self.field.begins = self.workspace();
    }

    /// It is there. The one before keeps nothing of what was typed for it.
    pub(super) fn field_in_new(
        &mut self,
        old: Option<WorkspaceId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.field.open && !self.field.text(cx).is_empty() {
            self.sync_field(window, cx);
            if let Some(workspace) = old.filter(|old| Some(*old) != self.workspace()) {
                let place = FieldPlace {
                    workspace,
                    page: None,
                };
                self.enqueue(crate::model::Ask::Draft(place, String::new()));
            }
            self.save_field(cx);
            self.suggest(cx);
        }
        self.field.begins = None;
        self.wait_in_field(window, cx);
    }

    /// The pointer came to the field or left it. What hangs from it at rest
    /// comes for one that stays, and not for one that crosses it.
    pub(super) fn point_field(
        &mut self,
        at: Option<gpui::Point<gpui::Pixels>>,
        pressed: bool,
        cx: &mut Context<Self>,
    ) {
        let field = self.field_bounds.dilate(zephium_ui::tokens::space::s8());
        let near = !pressed && at.is_some_and(|at| field.contains(&at));
        if near == self.field.near {
            return;
        }
        self.field.near = near;
        let wait = match near {
            true => motion::near(),
            false => motion::cool(),
        };
        self.field.turns = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |s, cx| {
                if s.field.meant != s.field.near {
                    s.field.meant = s.field.near;
                    cx.notify();
                }
            });
        }));
    }

    /// Whether the two one can turn to hang out under the closed field: as an
    /// invitation where nothing stands yet, else only for who comes to it.
    fn field_invites(&self, cx: &gpui::App) -> bool {
        let bare = self.cards().is_empty()
            && self.working.new.is_none()
            && self.session_layer.read(cx).works.is_empty()
            && self.answer_layer.read(cx).is_empty();
        bare || self.field.meant || self.field.waits
    }

    /// In a workspace with nothing in it the keyboard is in the field, as in
    /// a new tab. A private window begins like that.
    pub(super) fn wait_in_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.place != Place::Canvas
            || !self.cards().is_empty()
            || (self.is_today() && !self.store.link.private)
            || self.field.open
        {
            return;
        }
        self.field.target = Target::New;
        self.sync_field(window, cx);
        if self.field.text(cx).is_empty() {
            self.field.wait(window, cx);
        } else {
            self.focus_canvas(window, cx);
        }
        cx.notify();
    }

    /// A key that reached the window from the canvas. A number may answer
    /// what a chosen session asks; else the key is free to write, and the
    /// system's text input brings what it writes.
    pub(super) fn canvas_key(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.place != Place::Canvas || !self.canvas.read(cx).focus_handle(cx).is_focused(window)
        {
            return false;
        }
        let plain = !(key.modifiers.platform || key.modifiers.control || key.modifiers.alt);
        if plain
            && let Some(text) = &key.key_char
            && self.session_answers(text, window, cx)
        {
            return true;
        }
        self.typing.taken = false;
        false
    }

    /// Writing on the canvas writes in what is chosen there, else in the
    /// field.
    pub(super) fn canvas_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Lands {
        if let Some(said) = self.session_writing(window, cx) {
            return Lands::Lines(said);
        }
        let chosen = self.canvas.read(cx).selection.focus.map(CardId::from);
        // Nor in a note of the workspace they are leaving.
        if let Some(note) = chosen
            .filter(|_| self.field.begins.is_none())
            .and_then(|id| self.notes.get(&id))
            .map(|v| v.0.clone())
            && let Some(lands) = note.update(cx, |note, cx| note.writing(window, cx))
        {
            return lands;
        }
        // Typing on the canvas starts afresh; a draft there is replaced.
        self.new_field(window, cx);
        let field = self.field.input.clone();
        field.update(cx, |s, cx| s.set_value("", window, cx));
        self.save_field(cx);
        Lands::Lines(field)
    }

    /// Says which suggestion the arrows came to. The keyboard stays in the
    /// words, so a screen reader is not there to see it.
    fn say_suggestion(&mut self, cx: &mut Context<Self>) {
        let (at, of) = (self.field.highlight, self.field.rows.len());
        if let Some(row) = self.field.rows.get(at) {
            let words = format!("{}, {} of {of}", row.name, at + 1);
            self.announce(&words, cx);
        }
    }

    pub(super) fn suggest(&mut self, cx: &mut Context<Self>) {
        self.suggest_with_site(None, cx);
    }

    fn suggest_with_site(&mut self, selected: Option<&str>, cx: &mut Context<Self>) {
        let typed = self.field.text(cx);
        let words = typed.trim();
        let here = self.field.target == Target::New;
        self.field.other = None;
        let rows = match words {
            words if self.field.against.is_some() && words.len() <= 4096 => {
                self.offer_against(words, cx)
            }
            words if self.field.site.is_some() && words.len() <= 4096 => {
                self.offer_site(words, here).unwrap_or_default()
            }
            "" if here && !self.agent_first() => self.offer_recent(),
            "" => Vec::new(),
            // The open page's own address, as the field was given it.
            words if !here && Some(words) == self.field.address.as_deref() => Vec::new(),
            words if words.len() > 4096 => Vec::new(),
            words if here && words.starts_with('/') && !self.store.link.private => {
                self.commands(typed.trim_start())
            }
            _ => self.offer(&typed, here, selected),
        };
        let mut rows = rows;
        let everywhere = self.field.site.is_none() && self.field.against.is_none();
        if everywhere
            && self.open_page_id().is_some()
            && !self.agent_first()
            && (words.is_empty()
                || words.len() >= 2
                    && "ask about this page".starts_with(&words.to_ascii_lowercase()))
        {
            let at = usize::from(!rows.is_empty() && (words.is_empty() || words.len() < 3));
            rows.insert(
                at,
                Row {
                    pick: Pick::Talk,
                    lead: super::creature::lead(),
                    name: "Ask about this page".into(),
                    detail: "Open beside the page".into(),
                    tag: None,
                },
            );
        }
        if everywhere && !self.store.link.private {
            self.local_choices(words, here, &mut rows, cx);
        }
        if everywhere && let Some(handed) = self.hands_on(words) {
            let (maker, who) = super::sessions::known(&handed.to);
            let row = Row {
                lead: Lead::Maker(maker),
                name: match handed.this {
                    true => format!("Give this to {who}").into(),
                    false => format!("Start {who}").into(),
                },
                detail: handed.words.clone().into(),
                tag: None,
                pick: Pick::Hand(handed),
            };
            rows.insert(0, row);
        }
        self.field.rows = rows;
        self.field.highlight = 0;
        self.field.by_keys = true;
        // With nothing typed, Return goes back to where the person was.
        self.field.glance =
            (words.is_empty() && !self.agent_first() && self.glancing(cx)).then_some(0);
        if self.agent_first() {
            self.read_models(cx);
        }
        gpui::App::notify(cx, self.window_layer.entity_id());
    }

    /// Reads again what the field knows of the person's pages. What it knew
    /// serves until then.
    pub(super) fn recall(&mut self) {
        use zephium_host::{contract::Ask, memory::MemoryAsk};
        let ask = Ask::Memory(MemoryAsk::Read(self.store.scope().0));
        // A busy owner is already reading; the next opening asks again.
        let _ = self.store.link.ask(ask);
    }

    /// The memory has news: the rows follow, and the chosen one stays chosen.
    pub(super) fn recalled(&mut self, cx: &mut Context<Self>) {
        if !self.field.open
            || self.field.folded
            || matches!(
                self.field.rows.first().map(|r| &r.pick),
                Some(Pick::Copy(_))
            )
        {
            return;
        }
        let (at, by_keys) = (self.field.highlight, self.field.by_keys);
        let chosen = self.field.rows.get(at).map(|r| r.pick.clone());
        let selected = match &chosen {
            Some(Pick::Go(url)) => Some(url.as_str()),
            _ => None,
        };
        self.suggest_with_site(selected, cx);
        if let Some(at) = self
            .field
            .rows
            .iter()
            .position(|r| Some(&r.pick) == chosen.as_ref())
            .or_else(|| {
                self.field
                    .rows
                    .iter()
                    .position(|r| matches!(r.pick, Pick::Search { .. }))
            })
        {
            self.field.highlight = at;
            self.field.by_keys = by_keys;
        }
    }

    /// Goes to a page that is open in another workspace.
    pub(super) fn open_away(
        &mut self,
        workspace: WorkspaceId,
        card: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_workspace(window, cx);
        self.then(
            crate::model::Ask::Enter(workspace),
            move |this, done, window, cx| {
                let there = done.is_some();
                this.switched(done, window, cx);
                if there {
                    this.touch(card);
                    this.open_card(card, window, cx);
                }
            },
        );
    }

    fn maps_enabled(&self) -> bool {
        self.draw_searches && self.pages.borrow().search().is_none_or(|s| s.can_map())
    }

    /// The mode a search from the field would use now.
    pub(super) fn field_mode(&self, cx: &gpui::App) -> Mode {
        self.field
            .mode
            .or_else(|| Mode::guess(&self.field.text(cx)))
            .unwrap_or_default()
    }

    /// Whether the words can go to either, so there is something to switch.
    fn can_turn(&self) -> bool {
        !self.store.link.private
    }

    /// Searching, or asking the agent.
    pub(super) fn turn_agent(&mut self, asks: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.field.suggestions = None;
        self.field.site = None;
        self.field.extra = None;
        self.field.typed_for = None;
        self.field.against = None;
        self.turn_target(asks, window, cx);
        self.field.agent = Some(asks);
        // A question goes on below; an address runs out of sight.
        self.field
            .input
            .update(cx, |s, cx| s.set_soft_wrap(asks, window, cx));
        self.one_line(window, cx);
        self.field.focus(window, cx);
        self.suggest(cx);
        if !asks {
            self.suggest_web(window, cx);
        }
        cx.notify();
    }

    /// Words typed over a page are for that page, but a question is not: they
    /// go along to a new one, and back when the person turns back.
    fn turn_target(&mut self, asks: bool, window: &mut Window, cx: &mut Context<Self>) {
        let to = match (asks, self.field.target) {
            (true, Target::Page(id)) => {
                self.field.turned = Some(id);
                Target::New
            }
            (false, Target::New) => match self.field.turned.take() {
                Some(id) if self.open_page_id() == Some(id) => Target::Page(id),
                _ => return,
            },
            _ => return,
        };
        let words = self.field.typed(cx).then(|| self.field.text(cx));
        if words.is_some() {
            self.field.clear(window, cx);
            self.save_field(cx);
        }
        if to != Target::New && words.is_none() {
            // Its own address again, as it was.
            return self.edit_field(window, cx);
        }
        self.field.target = to;
        self.sync_field(window, cx);
        if let Some(words) = words {
            self.write_in_field(&words, window, cx);
        }
    }

    /// Whether the agent is first: the switch stands on Agent.
    pub(super) fn agent_first(&self) -> bool {
        self.field.agent == Some(true)
            || matches!(
                self.field.rows.first(),
                Some(Row {
                    pick: Pick::Agent(_),
                    ..
                })
            )
    }

    /// What was picked for which words comes first the next time.
    fn learn(&mut self, pick: &Pick, spoken: bool, cx: &gpui::App) {
        use zephium_find::What;
        use zephium_host::{contract::Ask, memory::MemoryAsk};
        let key = match pick {
            Pick::Go(url) => What::Page(url.clone()).key(),
            Pick::Card(card) | Pick::Away(_, card) => match self.card_url(*card) {
                Some(url) => What::Page(url.to_string()).key(),
                None => return,
            },
            Pick::App(id) => What::Own(*id).key(),
            Pick::Workspace(id) => What::Workspace(*id).key(),
            Pick::Notebook(id) => What::Note(*id).key(),
            Pick::Workflow(id) => What::Workflow(*id).key(),
            Pick::Search { .. } => Some(String::new()),
            _ => return,
        };
        if let Some(key) = key.filter(|_| !self.store.link.private) {
            let typed = if spoken {
                String::new()
            } else {
                self.field.text(cx)
            };
            // Nothing is lost when the owner is busy: it is only a habit.
            let picked = MemoryAsk::Picked { typed, key };
            let _ = self.store.link.ask(Ask::Memory(picked));
        }
    }

    pub(super) fn pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_field(pick, false, window, cx)
    }
    pub(super) fn pick_spoken(&mut self, pick: Pick, w: &mut Window, cx: &mut Context<Self>) {
        self.choose_field(pick, true, w, cx)
    }
    fn choose_field(
        &mut self,
        pick: Pick,
        spoken: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let depth = if spoken {
            Default::default()
        } else {
            self.field_depth()
        };
        // What is added is drawn on the canvas, whatever page is open.
        let target = if spoken || depth != Default::default() {
            Target::New
        } else {
            self.field.target
        };
        let Some(at) = self.field_place() else { return };
        self.show_panel(None, cx);
        self.learn(&pick, spoken, cx);
        if let Pick::Agent(words) | Pick::Search { words, .. } = &pick
            && let Some(condition) = super::watch::request(words)
        {
            if let Some(id) = self
                .open_page_id()
                .or_else(|| self.canvas_selection(cx).first().copied())
            {
                return self.watch_card(id, condition, None, window, cx);
            }
            return self.notice("Choose a page or a piece to watch first.", cx);
        }
        if let Pick::Copy(answer) = &pick {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(answer.copy.clone()));
            self.confirmed("Result copied", cx);
            return;
        }
        if let (Pick::Search { words, .. }, Target::New, true) =
            (&pick, target, self.maps_enabled())
        {
            let mode = if spoken {
                Mode::guess(words).unwrap_or_default()
            } else {
                self.field_mode(cx)
            };
            let query = words.clone();
            // It is for this one search, and what is left changes with it.
            if self.field.extra.take().is_some() {
                self.field.offers_at = None;
            }
            self.field.close(window, cx);
            if !spoken {
                self.sent_field(at, &self.field.text(cx), window, cx);
            }
            if self.place != Place::Canvas {
                self.go_back(window, cx);
            }
            if self.field.against.take().is_some_and(|_| !spoken) {
                self.compare_next(cx);
            }
            self.begin_search(
                super::search::Search {
                    query: query.clone().into(),
                    mode,
                },
                cx,
            );
            cx.emit(SearchAsked { query, mode, depth });
            self.focus_canvas(window, cx);
            cx.notify();
            return;
        }
        let typed = if spoken {
            String::new()
        } else {
            self.field.text(cx)
        };
        self.field.close(window, cx);
        // The choice is made: the keyboard goes back to where the work is.
        self.return_focus(window, cx);
        use crate::model::{Ask, Intent, Open};
        let morning = matches!(pick, Pick::MorningAddress(_));
        let create = move |this: &mut Self, ask, words: String, cx: &mut Context<Self>| {
            let page = matches!(&ask, Ask::Edit(Intent::Open { .. }));
            let asked = if spoken {
                this.store.link.ask(ask)
            } else {
                this.store.link.from_field(at, ask)
            };
            this.track(
                asked,
                false,
                Some(Box::new(move |this, done, w, cx| {
                    if done.is_some() {
                        if !spoken {
                            this.accepted_creation(at, &words, w, cx);
                        }
                        if page {
                            if morning && let Some(id) = done.as_ref().and_then(|d| d.card) {
                                this.prepare_morning(id, cx);
                            }
                            this.page_saved(Origin::Field, None, done, w, cx)
                        } else {
                            this.note_saved(done, w, cx)
                        }
                    } else {
                        this.notice(
                            if spoken {
                                "Couldn’t open the page. Please try again."
                            } else {
                                "Couldn’t save. Your words are still in the field"
                            },
                            cx,
                        )
                    }
                })),
            );
            cx.notify();
        };
        let open = move |this: &mut Self, url, words, cx: &mut Context<Self>| {
            let page = Intent::Open {
                content: Open::Page {
                    url,
                    title: String::new(),
                },
                origin: Origin::Field,
            };
            create(this, Ask::Edit(page), words, cx)
        };
        // Sent words stop being a draft once what they asked for is under way;
        // the agent's only once its run is accepted.
        let mut sent = true;
        match (pick, target) {
            (Pick::Reopen(id, rev), _) => self.reopen(Some((id, rev)), window, cx),
            (Pick::Task(title), _) => {
                let written = super::places::words::read(&title, self.today());
                if written.title.is_empty() || written.labels.len() > 32 {
                    return self.notice("Give the task a title and at most 32 labels.", cx);
                }
                let task = self.written_task(&written, false);
                let scope = self.store.scope().0;
                self.then(
                    Ask::Edit(Intent::SaveTask(Box::new(task))),
                    move |s, done, w, cx| {
                        if done.is_some() && s.store.scope().0 == scope {
                            s.sent_field(at, &typed, w, cx);
                            s.confirmed("Task added", cx);
                        }
                    },
                );
                cx.notify();
                return;
            }
            (Pick::Notebook(id), _) => self.open_notebook(id, Default::default(), window, cx),
            (Pick::Browser(id), _) => {
                if let Some(command) = super::places::keys::KNOWN.iter().find(|c| c.id == id) {
                    let focus = self.focus.clone();
                    let action = (command.action)();
                    window.defer(cx, move |w, cx| {
                        focus.dispatch_action(action.as_ref(), w, cx)
                    });
                }
            }
            (Pick::Focus(n), _) => {
                self.start_focus(n, None, cx);
                self.return_focus(window, cx);
            }
            (Pick::Copy(_), _) => return,
            (
                Pick::Go(url) | Pick::Site(url) | Pick::Engine(url) | Pick::Search { url, .. },
                Target::Page(id),
            ) => {
                if !self.pages.borrow_mut().navigate(id, &url) {
                    // A document holds only its file, and a page may have
                    // gone. The address opens beside it then.
                    return open(self, url, typed, cx);
                }
                self.return_focus(window, cx);
            }
            (
                Pick::MorningAddress(url)
                | Pick::Go(url)
                | Pick::Site(url)
                | Pick::Engine(url)
                | Pick::Search { url, .. },
                Target::New,
            ) => return open(self, url, typed, cx),
            (Pick::Agent(words), _) => {
                sent = false;
                self.field.pending = Some((at, typed.clone()));
                if !spoken {
                    // As the piece shows it.
                    self.field.attached = self.comes_along();
                }
                let with = With {
                    selected: self.attached(),
                    whose: Whose::Typed,
                    ..Default::default()
                };
                self.begin_agent(words, None, with, window, cx)
            }
            (Pick::Beside(id), _) => {
                self.compare_with(id, cx);
                self.focus_canvas(window, cx);
            }
            (Pick::Card(id), _) => {
                if self.place == Place::Canvas
                    && !self
                        .card(id)
                        .is_some_and(|c| matches!(c.kind, CardKind::Page(_)))
                {
                    self.go_to(id, cx);
                    self.focus_canvas(window, cx);
                } else {
                    self.open_card(id, window, cx);
                }
            }
            (Pick::Away(w, card), _) => self.open_away(w, card, window, cx),
            (Pick::Workspace(w), _) => self.switch_workspace(w, window, cx),
            (Pick::App(app), _) => self.open_app(app, window, cx),
            (Pick::Note(text), _) => {
                return create(
                    self,
                    Ask::Note {
                        note: None,
                        text: text.into(),
                    },
                    typed,
                    cx,
                )
            }
            (Pick::Workflow(id), _) => {
                self.flow_intent(super::flow::FlowIntent::Run(id), cx);
            }
            (Pick::Talk, _) => self.open_talk(window, cx),
            (Pick::Hand(handed), _) => self.give_over(handed, window, cx),
            (Pick::Calendar, _) => self.open_calendar(false, window, cx),
            (Pick::Morning, _) => {
                self.new_field(window, cx);
                self.type_in_field("/morning ", window, cx);
                return;
            }
            (Pick::MorningPage(id), _) => {
                if self.card(id).is_none() {
                    return;
                }
                self.prepare_morning(id, cx);
                if self.open_page_id() != Some(id) {
                    self.open_card(id, window, cx);
                }
            }
            (Pick::MorningAddress(_), _) => return,
            (Pick::Record, _) => {
                self.flow_intent(super::flow::FlowIntent::Record, cx);
            }
        }
        if sent && !spoken {
            self.sent_field(at, &typed, window, cx);
        }
        cx.notify();
    }

    /// The agent took the words sent from the field: they are no longer a
    /// draft. Called with `false` when it did not take them.
    pub(super) fn field_accepted(
        &mut self,
        accepted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((at, words)) = self.field.pending.take()
            && accepted
        {
            self.sent_field(at, &words, window, cx);
            cx.notify();
        }
    }

    /// An app owns its page across workspaces.
    pub(super) fn open_app(
        &mut self,
        app: ResourceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field.close(window, cx);
        self.then(
            crate::model::Ask::App(zephium_core::product::AppAction::Show(app)),
            |this, d, w, cx| {
                if let Some(id) = d.and_then(|d| d.card)
                    && this.store.state.canvas.front() == Some(id)
                {
                    this.show_page(id, w, cx);
                }
            },
        );
    }

    /// Escape in the field: first the suggestions go, the words and the focus
    /// stay; then the field closes and the focus goes back where it was.
    pub(super) fn field_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.field.open && !self.field.folded && self.field.typed(cx) {
            self.field.suggestions = None;
            self.field.folded = true;
        } else {
            self.field.close(window, cx);
            self.return_focus(window, cx);
        }
        cx.notify();
    }

    /// After a site's name Tab goes there; else it turns between searching
    /// and the agent. A binding, as the window's own Tab comes before keys.
    pub(super) fn field_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing(window, cx) || !self.field.focused(window, cx) {
            return cx.propagate();
        }
        if self.field.waits {
            self.focus_canvas(window, cx);
            self.walk_offers("down", window, cx);
            return;
        }
        let words = self.field.text(cx);
        if self.field.folded {
            cx.propagate();
        } else if let Some(site) = self.site_named(&words) {
            self.field.clear(window, cx);
            self.turn_site(Some(site), window, cx);
            self.field.typed_for = Some(words);
        } else if self.can_turn() {
            self.turn_agent(!self.agent_first(), window, cx);
        }
    }

    /// An arrow goes along what is under the line, and moves in the words
    /// only where that is meant.
    fn field_walk(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(keystroke) = gpui::Keystroke::parse(key) else {
            return;
        };
        let pressed = KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: false,
        };
        self.field_key(&pressed, window, cx);
    }

    pub(super) fn field_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let n = self.field.rows.len();
        let key = e.keystroke.key.as_str();
        if self.choosing(window, cx) {
            return self.models_key(e, window, cx);
        }
        // A menu of the field has its own keys.
        if !self.field.focused(window, cx) {
            return;
        }
        if self.field.waits {
            // Nothing is under the line: these keys are for what lies here.
            if matches!(key, "up" | "down" | "escape") {
                self.focus_canvas(window, cx);
                if key != "escape" {
                    self.walk_offers("down", window, cx);
                }
                cx.stop_propagation();
                window.prevent_default();
            }
            return;
        }
        let words = self.field.text(cx);
        if key == "backspace" && words.is_empty() && self.field.against.is_some() {
            self.compare_no_more(window, cx);
            cx.stop_propagation();
            return;
        }
        if key == "backspace" && words.is_empty() && self.give_back(window, cx) {
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        if words.is_empty() && self.glancing(cx) && self.glance_key(key, window, cx) {
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        // In several lines these go from one to the next.
        if matches!(key, "up" | "down") && self.agent_first() && self.field.tall.target() > 0. {
            return;
        }
        match key {
            "enter" if e.keystroke.modifiers.alt && !self.field.folded => {
                if let Some(
                    Pick::Go(url) | Pick::Site(url) | Pick::Engine(url) | Pick::Search { url, .. },
                ) = self.field.rows.get(self.field.highlight).map(|r| &r.pick)
                    && let Some(place) = self.field_place()
                {
                    let words = self.field.text(cx);
                    let asked = self
                        .store
                        .link
                        .from_field(place, crate::model::Ask::Background(url.clone()));
                    self.track(
                        asked,
                        false,
                        Some(Box::new(move |s, done, w, cx| {
                            if done.is_some() {
                                s.accepted_creation(place, &words, w, cx);
                                s.confirmed("Opened in the background", cx);
                            }
                        })),
                    );
                    self.field.close(window, cx);
                    self.return_focus(window, cx);
                }
                cx.stop_propagation();
                window.prevent_default();
            }
            "down" if n > 0 => {
                if self.field.folded {
                    self.field.folded = false;
                } else {
                    self.field.highlight = (self.field.highlight + 1) % n;
                }
                self.field.by_keys = true;
                self.say_suggestion(cx);
                cx.stop_propagation();
            }
            "up" if n > 0 && !self.field.folded => {
                self.field.highlight = (self.field.highlight + n - 1) % n;
                self.field.by_keys = true;
                self.say_suggestion(cx);
                cx.stop_propagation();
            }
            "escape" => {
                self.field_escape(window, cx);
                cx.stop_propagation();
            }
            _ => return,
        }
        cx.notify();
    }
}

pub(super) fn card_sign(kind: &CardKind) -> Sign {
    match kind {
        CardKind::Search(_) => Sign::Search,
        CardKind::Page(_) => Sign::Page,
        CardKind::Note(_) => Sign::Note,
        CardKind::Task(_) => Sign::Task,
        CardKind::Image(_) | CardKind::Piece(_) => Sign::Picture,
        _ => Sign::File,
    }
}
