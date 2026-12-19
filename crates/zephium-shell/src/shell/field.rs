//! The field: type an address or words, or find a card, workspace or app.

use std::collections::VecDeque;
use std::ops::Range;
use zephium_core::product::{FieldPlace, MAX_FIELD_DRAFTS};

use gpui::prelude::FluentBuilder as _;
use gpui::Focusable as _;
use gpui::StatefulInteractiveElement as _;
use gpui::{
    div, px, AnyElement, AppContext as _, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, SharedString, Styled, Subscription,
    Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_ui::activity::{AgentState, StateMark};
use zephium_ui::field::{self as ui, measure, FieldRow};
use zephium_ui::look::{radius, space, text, Elevation};
use zephium_ui::style::TextStyled;
use zephium_ui::{Glyph, Icon, IconName, Keys};

use super::search::Mode;
use super::{Chrome, Place, SearchAsked, Shell};
use crate::model::{CardId, CardKind, Origin, ResourceId, WorkspaceId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// Opens a new card.
    New,
    /// Goes somewhere else in this page.
    Page(CardId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Go(String),
    Search {
        url: String,
        words: String,
    },
    Card(CardId),
    Workspace(WorkspaceId),
    App(ResourceId),
    Note(String),
    Workflow(u64),
    Record,
    Agent(String),
    /// What the finished run made.
    Result,
}

pub struct Row {
    pub pick: Pick,
    pub glyph: Glyph,
    pub title: SharedString,
    pub detail: SharedString,
}

/// Where a draft was typed: the workspace, and a new card or an open page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place2 {
    Stored(FieldPlace),
    Preview(Option<WorkspaceId>, Target),
}

/// What was typed and not sent, with where the caret and selection were.
#[derive(Clone, Debug, PartialEq)]
struct Draft {
    text: String,
    selection: Range<usize>,
    reversed: bool,
}

pub struct FieldState {
    pub input: Entity<InputState>,
    pub target: Target,
    pub rows: Vec<Row>,
    pub highlight: usize,
    /// The place to continue that the arrow keys reached, on an empty Today.
    pub tile: Option<usize>,
    /// Shown over an open page.
    pub shown: bool,
    /// The search mode chosen with Tab, over the one the words suggest.
    pub mode: Option<Mode>,
    /// Searching or the agent, when chosen over what the words suggest.
    pub agent: Option<bool>,
    /// The working agent's run, opened from the field.
    pub run_open: bool,
    /// The suggestions put away with Escape, the words kept.
    pub folded: bool,
    /// The field opening and closing.
    pub motion: ui::Motion,
    /// Whether the field shows the decision a run waits for, so the sheet
    /// under it stays away.
    pub hosts_stop: bool,
    /// Where the words in the input were typed.
    at: Place2,
    /// Words typed elsewhere and not sent, by where they were typed.
    drafts: VecDeque<(Place2, Draft)>,
    /// Words sent to the agent, cleared once the run is accepted.
    pending: Option<(Place2, String)>,
    /// The open page's address as the field was given it: not a draft.
    address: Option<String>,
}

impl FieldState {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>, subs: &mut Vec<Subscription>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search, open or ask"));
        subs.push(cx.subscribe_in(&input, window, Shell::field_event));
        Self {
            input,
            target: Target::New,
            rows: Vec::new(),
            highlight: 0,
            tile: None,
            shown: false,
            mode: None,
            agent: None,
            run_open: false,
            folded: false,
            motion: ui::Motion::default(),
            hosts_stop: false,
            at: Place2::Preview(None, Target::New),
            drafts: VecDeque::new(),
            pending: None,
            address: None,
        }
    }

    pub(super) fn restore(&mut self, drafts: Vec<(FieldPlace, String)>) {
        for (place, text) in drafts {
            let end = text.len();
            self.drafts.push_back((
                Place2::Stored(place),
                Draft {
                    text,
                    selection: end..end,
                    reversed: false,
                },
            ));
        }
    }

    fn take(&mut self, at: Place2) -> Option<Draft> {
        let i = self.drafts.iter().position(|v| v.0 == at)?;
        self.drafts.remove(i).map(|v| v.1)
    }

    pub fn focus(&self, window: &mut Window, cx: &mut gpui::App) {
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
        self.shown = false;
        self.rows.clear();
        self.highlight = 0;
        self.tile = None;
        self.mode = None;
        self.agent = None;
        self.folded = false;
    }

    /// Empties the field: the words were sent, or the person cleared them.
    pub fn clear(&mut self, window: &mut Window, cx: &mut gpui::App) {
        self.take(self.at);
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
    fn move_to(&mut self, at: Place2, window: &mut Window, cx: &mut gpui::App) {
        if at == self.at {
            return;
        }
        let kept = self
            .draft(cx)
            .filter(|d| Some(&d.text) != self.address.as_ref());
        self.address = None;
        match kept {
            Some(d) => {
                self.drafts.push_front((self.at, d));
                self.drafts.truncate(MAX_FIELD_DRAFTS);
            }
            None => {
                self.take(self.at);
            }
        }
        self.at = at;
        let next = self.take(at);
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
    fn forget(&mut self, at: Place2, words: &str, window: &mut Window, cx: &mut gpui::App) -> bool {
        if self.at == at {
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
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.save_field(cx);
                self.field.folded = false;
                self.suggest(cx)
            }
            // Cmd/Ctrl+Return gives the words to the agent.
            InputEvent::PressEnter {
                secondary: true, ..
            } => {
                let ask = self
                    .field
                    .rows
                    .iter()
                    .find(|r| matches!(r.pick, Pick::Agent(_)))
                    .map(|r| r.pick.clone());
                match ask {
                    Some(pick) => self.pick(pick, window, cx),
                    None => self.accept_field(window, cx),
                }
            }
            InputEvent::PressEnter { .. } => self.accept_field(window, cx),
            InputEvent::Blur => {
                if self.place != Place::Canvas && self.field.shown {
                    self.field.close(window, cx);
                } else {
                    self.field.rows.clear();
                }
                cx.notify();
            }
            InputEvent::Focus => {
                self.field.folded = false;
                self.suggest(cx);
            }
        }
    }

    fn save_field(&self, cx: &gpui::App) {
        if let Place2::Stored(place) = self.field.at {
            let text = self.field.text(cx);
            let body = if Some(&text) == self.field.address.as_ref() {
                String::new()
            } else {
                text
            };
            self.enqueue(
                self.scope,
                crate::model::Job::Draft(place, body),
                crate::model::After::Sync,
            );
        }
    }

    pub(super) fn accepted_creation(
        &mut self,
        place: FieldPlace,
        text: &str,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        self.field.forget(Place2::Stored(place), text, window, cx);
    }

    fn sent_field(&mut self, at: Place2, words: &str, window: &mut Window, cx: &mut gpui::App) {
        if self.field.forget(at, words, window, cx)
            && let Place2::Stored(place) = at
        {
            self.enqueue(
                self.scope,
                crate::model::Job::Draft(place, String::new()),
                crate::model::After::Sync,
            );
        }
    }

    /// Where words typed in the field now belong.
    fn field_place(&self) -> Place2 {
        let target = match (self.place, self.field.target) {
            (Place::Canvas, _) => Target::New,
            (_, t) => t,
        };
        if let Some(product) = self.store.product()
            && let Some(workspace) = product.state.native.workspace
        {
            let page = match target {
                Target::New => None,
                Target::Page(id) => match product.state.bindings.cards.get(&id) {
                    Some((id, _)) => Some(*id),
                    None => return Place2::Preview(self.workspace(), target),
                },
            };
            return Place2::Stored(FieldPlace { workspace, page });
        }
        Place2::Preview(self.workspace(), target)
    }

    /// Keeps the field's words with the place they were typed in: leaving a
    /// workspace or page keeps them there, coming back brings them back.
    pub(super) fn sync_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.field_place();
        self.field.move_to(at, window, cx);
    }

    /// Cmd/Ctrl+L: the field, for the open page's address or a new card.
    pub(super) fn edit_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.open_page_id() {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
            let url = self
                .info
                .get(&id)
                .map(|i| i.url.clone())
                .unwrap_or_default();
            self.field.target = Target::Page(id);
            self.field.shown = true;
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
        } else {
            self.new_field(window, cx);
        }
        self.suggest(cx);
    }

    /// Cmd/Ctrl+T: the field, for a new card. Words typed for a new card and
    /// not sent are still there.
    pub(super) fn new_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.place.card() {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        }
        self.field.target = Target::New;
        self.field.shown = self.place != Place::Canvas;
        self.sync_field(window, cx);
        self.field.focus(window, cx);
        self.suggest(cx);
    }

    /// Writing on the canvas writes in the chosen note, else in the field.
    pub(super) fn type_on_canvas(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let m = key.modifiers;
        let Some(text) = key.key_char.clone().filter(|t| {
            !t.trim().is_empty()
                && !t.chars().any(char::is_control)
                && !(m.platform || m.control || m.alt || m.function)
        }) else {
            return false;
        };
        if self.place != Place::Canvas || !self.canvas.read(cx).focus_handle(cx).is_focused(window)
        {
            return false;
        }
        let chosen = self.canvas.read(cx).selection.focus;
        if let Some(note) = chosen
            .and_then(|id| self.notes.get(&id))
            .map(|v| v.0.clone())
        {
            note.update(cx, |n, cx| n.write(text, window, cx));
            return true;
        }
        // Typing on the canvas starts afresh; a draft there is replaced.
        self.new_field(window, cx);
        self.field.input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
        });
        self.save_field(cx);
        self.suggest(cx);
        true
    }

    pub(super) fn suggest(&mut self, cx: &mut Context<Self>) {
        let typed = self.field.text(cx);
        let words = typed.trim();
        let mut rows = Vec::new();
        let can_ask = self.field.target == Target::New && self.store.product().is_some();
        if words.is_empty() && can_ask && self.result_ready() {
            rows.push(Row {
                pick: Pick::Result,
                glyph: IconName::TaskDone.into(),
                title: self.result_name().unwrap_or_default(),
                detail: "Result".into(),
            });
        }
        if !words.is_empty() && words.len() <= 4096 {
            let lower = words.to_lowercase();
            // A workflow answers to its command, and to its name.
            if self.field.target == Target::New {
                let slash = lower.strip_prefix('/');
                for w in &self.flow.workflows {
                    let hit = match slash {
                        Some(c) => w
                            .command
                            .to_lowercase()
                            .trim_start_matches('/')
                            .starts_with(c),
                        None => lower.len() >= 3 && w.name.to_lowercase().contains(&lower),
                    };
                    if hit && rows.len() < 4 {
                        rows.push(Row {
                            pick: Pick::Workflow(w.id),
                            glyph: IconName::Play.into(),
                            title: w.name.clone(),
                            detail: w.command.clone(),
                        });
                    }
                }
                if slash.is_some_and(|c| "record".starts_with(c) || c.is_empty()) {
                    rows.push(Row {
                        pick: Pick::Record,
                        glyph: IconName::Stop.into(),
                        title: "Record a workflow".into(),
                        detail: "Workflow".into(),
                    });
                }
                if slash.is_some() {
                    self.field.rows = rows;
                    self.field.highlight = 0;
                    cx.notify();
                    return;
                }
            }
            let mut agent_first = false;
            if let Some(url) = zephium_core::navigation::classify(words) {
                let url = url.to_string();
                if zephium_core::navigation::is_query(words) {
                    rows.push(Row {
                        pick: Pick::Search {
                            url,
                            words: words.to_owned(),
                        },
                        glyph: IconName::Search.into(),
                        title: words.to_owned().into(),
                        detail: "Search".into(),
                    });
                    if can_ask && let Some(product) = self.store.product() {
                        let profile = product.scope().0.profile;
                        let field = zephium_search::Field::new(profile, []);
                        agent_first = matches!(
                            field.understand(profile, words),
                            Ok(zephium_search::Action::Question(_))
                        );
                    }
                } else {
                    rows.push(Row {
                        glyph: IconName::Globe.into(),
                        title: crate::media::site(&url)
                            .map(|s| format!("{s}{}", path_of(&url)))
                            .unwrap_or_else(|| url.clone())
                            .into(),
                        pick: Pick::Go(url),
                        detail: "Site".into(),
                    });
                }
            }
            if can_ask {
                let agent = Row {
                    pick: Pick::Agent(words.to_owned()),
                    glyph: IconName::Task.into(),
                    title: words.to_owned().into(),
                    detail: "Agent".into(),
                };
                if agent_first {
                    rows.insert(0, agent)
                } else {
                    rows.insert(rows.len().min(1), agent)
                }
            }
            if self.field.target == Target::New {
                let board = self.board.borrow();
                for c in self.cards() {
                    let Some(face) = board.faces.get(&c.id) else {
                        continue;
                    };
                    let hay = format!(
                        "{} {}",
                        face.title.to_lowercase(),
                        face.url.as_deref().unwrap_or("").to_lowercase()
                    );
                    if hay.contains(&lower) && rows.len() < 6 {
                        let glyph = match board.icon(c.id, face.site.as_deref()) {
                            Some(icon) => Glyph::Image(icon),
                            None => card_icon(c.kind).into(),
                        };
                        rows.push(Row {
                            pick: Pick::Card(c.id),
                            glyph,
                            title: face.title.clone(),
                            detail: "Card".into(),
                        });
                    }
                }
                for w in &self.snap.active {
                    if w.title().to_lowercase().contains(&lower)
                        && Some(w.id) != self.workspace()
                        && rows.len() < 7
                    {
                        rows.push(Row {
                            pick: Pick::Workspace(w.id),
                            glyph: if w.day.is_some() {
                                IconName::Today.into()
                            } else {
                                IconName::Canvas.into()
                            },
                            title: w.title().to_owned().into(),
                            detail: "Workspace".into(),
                        });
                    }
                }
                for a in &self.snap.apps {
                    if a.title.to_lowercase().starts_with(&lower) && rows.len() < 8 {
                        let site = crate::media::site(&a.url);
                        rows.push(Row {
                            pick: Pick::App(a.id),
                            glyph: match board.site_icon(site.as_deref().unwrap_or("")) {
                                Some(icon) => Glyph::Image(icon),
                                None => Glyph::letter(&a.title),
                            },
                            title: a.title.clone().into(),
                            detail: "App".into(),
                        });
                    }
                }
                drop(board);
                rows.push(Row {
                    pick: Pick::Note(words.to_owned()),
                    glyph: IconName::Note.into(),
                    title: words.to_owned().into(),
                    detail: "Note".into(),
                });
            }
        }
        // The switch puts searching or the agent first, over the guess.
        if let Some(agent) = self.field.agent
            && let Some(i) = rows.iter().position(|r| {
                if agent {
                    matches!(r.pick, Pick::Agent(_))
                } else {
                    matches!(r.pick, Pick::Search { .. } | Pick::Go(_))
                }
            })
        {
            let row = rows.remove(i);
            rows.insert(0, row);
        }
        self.field.rows = rows;
        self.field.highlight = 0;
        cx.notify();
    }

    /// The mode a search from the field would use now.
    pub(super) fn field_mode(&self, cx: &gpui::App) -> Mode {
        self.field
            .mode
            .or_else(|| Mode::guess(&self.field.text(cx)))
            .unwrap_or_default()
    }

    /// Whether the field offers a search drawn on the canvas.
    fn offers_modes(&self) -> bool {
        self.draw_searches
            && self.field.target == Target::New
            && matches!(
                self.field.rows.first(),
                Some(Row {
                    pick: Pick::Search { .. },
                    ..
                })
            )
    }

    /// Whether the agent is first: the switch stands on Agent.
    fn agent_first(&self) -> bool {
        matches!(
            self.field.rows.first(),
            Some(Row {
                pick: Pick::Agent(_),
                ..
            })
        )
    }

    fn pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.field.target;
        let at = self.field_place();
        if let (Pick::Search { words, .. }, Target::New, true) = (&pick, target, self.draw_searches)
        {
            let mode = self.field_mode(cx);
            let query = words.clone();
            self.field.close(window, cx);
            self.sent_field(at, &self.field.text(cx), window, cx);
            if self.place != Place::Canvas {
                self.go_back(window, cx);
            }
            self.begin_search(
                super::search::Search {
                    query: query.clone().into(),
                    mode,
                    about: None,
                },
                cx,
            );
            cx.emit(SearchAsked { query, mode });
            self.focus_canvas(window, cx);
            cx.notify();
            return;
        }
        let typed = self.field.text(cx);
        self.field.close(window, cx);
        if let Place2::Stored(place) = at
            && let Some(product) = self.store.product()
        {
            use crate::model::{After, Draft, Intent, Job, Open};
            let creation = match (&pick, target) {
                (Pick::Go(url) | Pick::Search { url, .. }, Target::New) => Some((
                    Intent::Open {
                        content: Open::Page {
                            url: url.clone(),
                            title: String::new(),
                        },
                        origin: Origin::Field,
                    },
                    After::Page(Origin::Field, None),
                )),
                (Pick::Note(text), _) => Some((
                    Intent::CreateObject(Draft::Note { text: text.clone() }),
                    After::Note,
                )),
                _ => None,
            };
            if let Some((intent, after)) = creation {
                if product
                    .send(
                        self.scope,
                        Job::Edit(intent),
                        After::Sent(place, typed, Box::new(after)),
                    )
                    .is_err()
                {
                    self.notice("Couldn’t save. Your words are still in the field", cx);
                }
                cx.notify();
                return;
            }
        }
        // Sent words stop being a draft once what they asked for is under way;
        // the agent's only once its run is accepted.
        let mut sent = true;
        match (pick, target) {
            (Pick::Go(url) | Pick::Search { url, .. }, Target::Page(id)) => {
                sent = self.pages.borrow_mut().navigate(id, &url);
                self.return_focus(window, cx);
            }
            (Pick::Go(url) | Pick::Search { url, .. }, Target::New) => {
                if let Some(id) = self.open_page(url, Origin::Field, window, cx) {
                    self.touch(id);
                    if self.place == Place::Canvas {
                        self.bring_into_view(id, cx);
                        self.focus_canvas(window, cx);
                    } else {
                        self.open_card(id, window, cx);
                    }
                } else {
                    sent = false;
                }
            }
            (Pick::Agent(words), _) => {
                sent = false;
                self.field.pending = Some((at, typed.clone()));
                self.start_agent(words, None, window, cx)
            }
            (Pick::Result, _) => {
                sent = false;
                self.run_intent(super::answer::RunIntent::Result, window, cx);
            }
            (Pick::Card(id), _) => {
                if self.place == Place::Canvas {
                    self.go_to(id, cx);
                    self.focus_canvas(window, cx);
                } else {
                    self.open_card(id, window, cx);
                }
            }
            (Pick::Workspace(w), _) => self.switch_workspace(w, window, cx),
            (Pick::App(app), _) => self.open_app(app, window, cx),
            (Pick::Note(text), _) => self.new_note(text, window, cx),
            (Pick::Workflow(id), _) => {
                self.flow_intent(super::flow::FlowIntent::Run(id), cx);
            }
            (Pick::Record, _) => {
                self.flow_intent(super::flow::FlowIntent::Record, cx);
            }
        }
        if sent {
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

    /// An app opens its page in this workspace, once.
    pub(super) fn open_app(
        &mut self,
        app: ResourceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let existing = self
            .cards()
            .iter()
            .find(|c| c.origin == Origin::App(app))
            .map(|c| c.id);
        let id = match existing {
            Some(id) => Some(id),
            None => {
                let url = self
                    .snap
                    .apps
                    .iter()
                    .find(|a| a.id == app)
                    .map(|a| a.url.clone());
                url.and_then(|url| self.open_page(url, Origin::App(app), window, cx))
            }
        };
        if let Some(id) = id {
            self.open_card(id, window, cx);
        }
    }

    /// Escape in the field: first the suggestions go, the words and the focus
    /// stay; then the field closes and the focus goes back where it was.
    pub(super) fn field_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.field.folded && !self.field.rows.is_empty() && !self.field.text(cx).is_empty() {
            self.field.folded = true;
        } else {
            self.field.close(window, cx);
            self.return_focus(window, cx);
        }
        cx.notify();
    }

    pub(super) fn field_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let n = self.field.rows.len();
        let key = e.keystroke.key.as_str();
        // With the run opened, keys belong to its line to steer it; Escape
        // folds it away.
        if self.field.run_open && !self.field.focused(window, cx) {
            if key == "escape" {
                self.field.run_open = false;
                self.return_focus(window, cx);
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        // On an empty workspace the arrow keys walk what it offers.
        if n == 0
            && self.field.text(cx).is_empty()
            && self.place == Place::Canvas
            && self.dock.target() < 0.5
        {
            let items = self.today_items();
            let last = items.len().saturating_sub(1);
            let tile = self.field.tile;
            let next = match (key, tile) {
                ("down" | "right", None) if !items.is_empty() => Some(Some(0)),
                ("down" | "right", Some(i)) => Some(Some((i + 1).min(last))),
                ("up" | "left", Some(0)) => Some(None),
                ("up" | "left", Some(i)) => Some(Some(i - 1)),
                ("enter", Some(i)) => {
                    if let Some(item) = items.get(i).cloned() {
                        cx.stop_propagation();
                        self.take_item(item, window, cx);
                        return;
                    }
                    None
                }
                _ => None,
            };
            if let Some(next) = next {
                self.field.tile = next;
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }
        let agent_row = self
            .field
            .rows
            .iter()
            .any(|r| matches!(r.pick, Pick::Agent(_)));
        if key == "tab" && agent_row && !self.field.folded {
            // Tab switches between searching and the agent.
            self.field.agent = Some(!self.agent_first());
            self.suggest(cx);
            cx.stop_propagation();
            return;
        }
        match key {
            "down" if n > 0 => {
                if self.field.folded {
                    self.field.folded = false;
                } else {
                    self.field.highlight = (self.field.highlight + 1) % n;
                }
                cx.stop_propagation();
            }
            "up" if n > 0 && !self.field.folded => {
                self.field.highlight = (self.field.highlight + n - 1) % n;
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

    /// The room the field leaves on each side of it.
    fn field_room(&self) -> f32 {
        room(self.sidebar.target() < 0.5, self.chrome)
    }

    /// The field's width in a content area `w` wide.
    pub(super) fn field_width(&self, w: f32) -> f32 {
        ui::width(w, self.field_room())
    }

    /// The field: a piece joined to the top edge of the content, the same in
    /// every place and the same width whatever it shows. It opens downward
    /// into the switch and suggestions, a run's detail, or a decision the
    /// run waits for.
    pub(super) fn render_field(
        &mut self,
        w: f32,
        h: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        self.sync_field(window, cx);
        let look = self.look;
        let over_page = self.place != Place::Canvas;
        let focused = self.field.focused(window, cx);
        let typed = self.field.text(cx);
        let empty = typed.is_empty();
        let open_card = self.place.card();
        // The run in this workspace speaks through the field.
        let line = (!over_page && !focused).then(|| self.run_line()).flatten();
        let width = self.field_width(w);
        let x = ((w - width) / 2.).round();
        let shell = cx.entity().downgrade();

        // What the bar says: the open card's address, the run, or the words.
        let address = (over_page && !focused)
            .then(|| open_card.and_then(|id| self.address_of(id)))
            .flatten();
        let bar = if let Some((glyph, host, rest)) = address {
            ui::address_bar(glyph, host, rest)
        } else if let Some(line) = &line {
            self.run_bar(line, width, cx)
        } else {
            let end = if focused {
                None
            } else if empty {
                Some(Keys(super::side::keys("L")).into_any_element())
            } else {
                let shell = shell.clone();
                Some(
                    zephium_ui::Button::icon("field-clear", IconName::Cancel, "Clear")
                        .size(zephium_ui::ButtonSize::Regular)
                        .on_click(move |window, cx| {
                            let _ = shell.update(cx, |this, cx| {
                                this.field.close(window, cx);
                                this.field.clear(window, cx);
                                this.save_field(cx);
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                )
            };
            ui::input_bar(ui::field_input(&self.field.input), focused, end)
        };

        // What it opens into.
        let mut parts: Vec<AnyElement> = Vec::new();
        let mut tall = 0.;
        self.field.hosts_stop = false;
        if focused && !self.field.folded {
            let agent_row = self
                .field
                .rows
                .iter()
                .any(|r| matches!(r.pick, Pick::Agent(_)));
            let agent_first = self.agent_first();
            if agent_row && !empty {
                let modes: Vec<(SharedString, bool)> = if self.offers_modes() {
                    let now = self.field_mode(cx);
                    Mode::ALL
                        .iter()
                        .map(|m| (SharedString::from(m.name()), *m == now))
                        .collect()
                } else {
                    Vec::new()
                };
                let on_agent = {
                    let shell = shell.clone();
                    ui::value_handler(move |agent: bool, _, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            this.field.agent = Some(agent);
                            this.suggest(cx);
                        });
                    })
                };
                let on_mode = {
                    let shell = shell.clone();
                    ui::value_handler(move |i: usize, _, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            if let Some(m) = Mode::ALL.get(i) {
                                this.field.mode = Some(*m);
                                this.field.agent = Some(false);
                                this.suggest(cx);
                            }
                        });
                    })
                };
                parts.push(ui::switch_row(agent_first, Some(on_agent)));
                tall += measure::SWITCH;
                if !agent_first && !modes.is_empty() {
                    parts.push(ui::modes_row(modes, Some(on_mode)));
                    tall += measure::MODES;
                }
            }
            if !empty && self.search.read(cx).offline() {
                parts.push(ui::note_row(
                    IconName::WifiOff,
                    "The last search couldn’t connect. Check your connection.",
                ));
                tall += measure::NOTE;
            }
            if !self.field.rows.is_empty() {
                let rows = self.field_rows(&typed, cx);
                let n = rows.len();
                let on_pick = {
                    let shell = shell.clone();
                    ui::value_handler(move |i: usize, window, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            if let Some(pick) = this.field.rows.get(i).map(|r| r.pick.clone()) {
                                this.pick(pick, window, cx)
                            }
                        });
                    })
                };
                parts.push(ui::rows(rows, self.field.highlight, Some(on_pick)));
                tall += ui::rows_height(n);
            }
        } else if let Some(line) = &line {
            if line.decides()
                && let Some((panel, h)) = self.stop_panel(width, cx)
            {
                self.field.hosts_stop = true;
                parts.push(panel);
                tall += h;
            } else if self.field.run_open
                && let Some((panel, h)) = self.run_panel(line, width, cx)
            {
                parts.push(panel);
                tall += h;
            }
        }
        let reduce = look.reduce_motion;
        self.field.motion.aim(ui::open_height(tall), reduce);
        if self.field.motion.step(cx.background_executor().now()) {
            window.request_animation_frame();
        }
        let motion = self.field.motion;
        let height = motion.height();
        let lifted = focused || !parts.is_empty() || motion.moving();
        let raise = if lifted {
            ui::Raise::Lifted
        } else if over_page {
            ui::Raise::Quiet
        } else {
            ui::Raise::Rest
        };
        let field = ui::Field::new(width, bar)
            .motion(&motion)
            .raise(raise)
            .panel(parts);

        let has_line = line.is_some();
        let piece = div()
            .id("field")
            .key_context("Field")
            .absolute()
            .left(px(x - measure::SHOULDER))
            .top_0()
            .occlude()
            .child(field)
            .capture_key_down(cx.listener(Self::field_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    if this.place != Place::Canvas && !this.field.focused(window, cx) {
                        this.edit_field(window, cx);
                    } else if has_line {
                        // The run's line and panel take their own clicks.
                    } else if !this.field.focused(window, cx) {
                        this.field.focus(window, cx);
                    }
                }),
            );

        let mut layer = div().absolute().top_0().left_0().size_full();
        // An empty workspace says where you are and offers a start, in the
        // middle of the canvas; it fades when the first card arrives, and
        // steps back while the field is open over it.
        let open = ((height - measure::BAR) / 80.).clamp(0., 1.);
        let leaving = (1. - self.dock.value().clamp(0., 1.)) * (1. - 0.75 * open);
        if leaving > 0.01 && !over_page {
            layer = layer.child(self.welcome(w, h, leaving, empty, cx));
        }
        let layer = layer.child(piece);
        let bounds = gpui::Bounds::new(
            gpui::point(px(x - measure::SHOULDER), px(0.)),
            gpui::size(px(width + measure::SHOULDER * 2.), px(height + 24.)),
        );
        Some((layer.into_any_element(), bounds))
    }

    /// The suggestions as the field draws them: the part that matches what
    /// was typed in bold, and what Return does on each.
    fn field_rows(&self, typed: &str, cx: &gpui::App) -> Vec<FieldRow> {
        let modes = self.offers_modes();
        let mode = self.field_mode(cx);
        let key = if cfg!(target_os = "macos") {
            "⌘↩"
        } else {
            "Ctrl ↩"
        };
        let agent_first = self.agent_first();
        self.field
            .rows
            .iter()
            .map(|row| {
                let echo = row.title.trim() == typed.trim();
                let mut r = FieldRow::new(row.glyph.clone(), row.title.clone())
                    .kind(row.detail.clone())
                    .verb(match &row.pick {
                        Pick::Agent(_) => "Ask the agent".to_string(),
                        Pick::Search { .. } if modes && mode != Mode::Everything => {
                            format!("Search {}", mode.name().to_lowercase())
                        }
                        Pick::Search { .. } => "Search".into(),
                        Pick::Note(_) => "Write a note".into(),
                        Pick::Workflow(_) => "Run".into(),
                        Pick::Record => "Record".into(),
                        Pick::Workspace(_) => "Switch".into(),
                        Pick::Card(_) if self.place == Place::Canvas => "Show".into(),
                        _ => "Open".into(),
                    });
                if !echo {
                    r = r.matching(typed);
                }
                if matches!(row.pick, Pick::Go(_)) {
                    r = r.address();
                }
                if matches!(row.pick, Pick::Agent(_)) && !agent_first {
                    r = r.key(key);
                }
                r
            })
            .collect()
    }

    /// What an empty workspace shows in the middle of its canvas: where you
    /// are, what waits for you, what you were doing, and a few good starts.
    fn welcome(
        &self,
        w: f32,
        h: f32,
        fade: f32,
        empty: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let col = (w - 96.).clamp(320., 760.);
        let left = ((w - col) / 2.).round();
        let items = self.today_items();
        // Today is named by its date; any other empty workspace by its name.
        let named = self
            .snap
            .canvas
            .as_ref()
            .filter(|c| c.workspace.day.is_none())
            .map(|c| c.workspace.title().to_owned());
        let title = named.clone().unwrap_or_else(today_line);
        let subtitle = if named.is_some() {
            "Nothing here yet. What you search, open or ask lands on this canvas."
        } else {
            "A new day. What you open or ask today lands here, and stays."
        };
        let lit = |i: usize| self.field.tile == Some(i);
        let section = |label: &'static str, count: Option<usize>| {
            div()
                .flex()
                .items_baseline()
                .gap(space::S6)
                .mb(space::S8)
                .child(
                    div()
                        .text_step(text::CALLOUT)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text.secondary)
                        .child(label),
                )
                .children(count.map(|n| {
                    div()
                        .text_step(text::CALLOUT)
                        .text_color(p.text.tertiary)
                        .child(n.to_string())
                }))
        };

        let mut body = div()
            .flex()
            .flex_col()
            .w(px(col))
            .child(
                div()
                    .text_size(text::LARGE_TITLE.size)
                    .line_height(text::LARGE_TITLE.line)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text.primary)
                    .one_line()
                    .child(title),
            )
            .child(
                div()
                    .mt(space::S6)
                    .text_step(text::READING)
                    .text_color(p.text.secondary)
                    .child(subtitle),
            );

        if empty {
            // What waits for you comes first.
            let waiting: Vec<(usize, super::places::TaskRow)> = items
                .iter()
                .enumerate()
                .filter_map(|(i, it)| match it {
                    TodayItem::Task(t) => self.places_task(*t).map(|row| (i, row)),
                    _ => None,
                })
                .collect();
            if !waiting.is_empty() {
                let n = waiting.len();
                body = body.child(
                    div()
                        .mt(px(36.))
                        .child(section("Needs you", Some(n)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .rounded(radius::PANEL)
                                .bg(if look.is_dark() {
                                    p.surface.content
                                } else {
                                    p.surface.overlay
                                })
                                .border_1()
                                .border_color(p.separator)
                                .shadow(look.depth(Elevation::Flat))
                                .overflow_hidden()
                                .children(waiting.into_iter().take(4).enumerate().map(
                                    |(k, (i, t))| {
                                        let id = t.id;
                                        let failed = t.state == super::places::TaskState::Failed;
                                        div()
                                            .id(("waits", id))
                                            .role(gpui::Role::Button)
                                            .aria_label(t.title.clone())
                                            .flex()
                                            .items_center()
                                            .gap(space::S12)
                                            .h(px(52.))
                                            .px(space::S16)
                                            .when(k > 0, |el| {
                                                el.border_t_1().border_color(p.separator)
                                            })
                                            .cursor_pointer()
                                            .when(lit(i), |el| el.bg(p.selection.inactive))
                                            .hover(move |s| s.bg(p.control.fill))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.field.tile = None;
                                                this.place_intent(
                                                    super::places::PlaceIntent::OpenTask(id),
                                                    window,
                                                    cx,
                                                );
                                            }))
                                            .child(StateMark::new(if failed {
                                                AgentState::Failed
                                            } else {
                                                AgentState::Waiting
                                            }))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .child(
                                                        div()
                                                            .one_line()
                                                            .text_step(text::BODY)
                                                            .medium()
                                                            .text_color(p.text.primary)
                                                            .child(t.title.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .one_line()
                                                            .text_step(text::CALLOUT)
                                                            .text_color(p.text.secondary)
                                                            .child(t.detail.clone()),
                                                    ),
                                            )
                                            .children(t.workspace.map(|(_, name)| {
                                                div()
                                                    .flex_none()
                                                    .max_w(px(180.))
                                                    .one_line()
                                                    .text_step(text::CALLOUT)
                                                    .text_color(p.text.tertiary)
                                                    .child(name)
                                            }))
                                            .child(
                                                Icon::new(IconName::ArrowRight)
                                                    .size(px(14.))
                                                    .color(p.text.tertiary),
                                            )
                                    },
                                )),
                        ),
                );
            }

            // What you were doing, as pictures of each workspace.
            let continuing: Vec<(usize, WorkspaceId)> = items
                .iter()
                .enumerate()
                .filter_map(|(i, it)| match it {
                    TodayItem::Continue(w) => Some((i, *w)),
                    _ => None,
                })
                .collect();
            if !continuing.is_empty() {
                body = body.child(
                    div()
                        .mt(px(36.))
                        .child(section("Pick up where you left off", None))
                        .child(self.continue_tiles(&continuing, col, cx)),
                );
            }

            // A few things that work at once, each put in the field to send
            // or change. No tour.
            let starts: Vec<(usize, Start)> = items
                .iter()
                .enumerate()
                .filter_map(|(i, it)| match it {
                    TodayItem::Start(s) => Some((i, s.clone())),
                    _ => None,
                })
                .collect();
            let gap = 12.;
            let card_w = ((col - gap * 2.) / 3.).floor();
            body = body.child(
                div().mt(px(36.)).child(section("Start", None)).child(
                    div()
                        .flex()
                        .gap(px(gap))
                        .children(starts.into_iter().map(|(i, start)| {
                            let (icon, kind) = match start.kind {
                                StartKind::Ask => (IconName::Task, "Agent"),
                                StartKind::Search => (IconName::Search, "Search the web"),
                                StartKind::Open => (IconName::Globe, "Open the site"),
                                StartKind::Note => (IconName::Note, "Write a note"),
                            };
                            let on = lit(i);
                            let text = start.text.clone();
                            div()
                                .id(("start", i))
                                .role(gpui::Role::Button)
                                .aria_label(text.clone())
                                .w(px(card_w))
                                .h(px(104.))
                                .p(px(14.))
                                .flex()
                                .flex_col()
                                .justify_between()
                                .rounded(radius::WINDOW)
                                .bg(if look.is_dark() {
                                    p.surface.content
                                } else {
                                    p.surface.overlay
                                })
                                .border_1()
                                .border_color(p.separator)
                                .shadow(look.depth(if on {
                                    Elevation::Popover
                                } else {
                                    Elevation::Flat
                                }))
                                .when(on, |el| el.shadow(look.focus_ring()))
                                .cursor_pointer()
                                .hover(move |s| s.border_color(p.control.border))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.field.tile = None;
                                    this.take_start(&start, window, cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(space::S6)
                                        .child(row_tile(icon.into(), &look))
                                        .child(
                                            div()
                                                .text_step(text::CALLOUT)
                                                .text_color(p.text.tertiary)
                                                .child(kind),
                                        ),
                                )
                                .child(
                                    div().h(px(38.)).flex().items_end().child(
                                        div()
                                            .text_step(text::BODY)
                                            .medium()
                                            .text_color(p.text.primary)
                                            .line_clamp(2)
                                            .child(text),
                                    ),
                                )
                        })),
                ),
            );

            // The keys worth knowing, once, quietly.
            let keys_line = |k: SharedString, what: &'static str| {
                div()
                    .flex()
                    .items_center()
                    .gap(space::S6)
                    .child(Keys(k))
                    .child(what)
            };
            body = body.child(
                div()
                    .mt(px(32.))
                    .flex()
                    .flex_wrap()
                    .gap(space::S20)
                    .text_step(text::CALLOUT)
                    .text_color(p.text.tertiary)
                    .child(keys_line(super::side::keys("L"), "Search, open or ask"))
                    .child(keys_line(
                        super::side::keys("\\"),
                        "Show or hide the sidebar",
                    ))
                    .child(keys_line("↓".into(), "Choose from here")),
            );
        }

        let top = (h * 0.15).clamp(72., 150.);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .opacity(fade)
                    .child(body),
            )
            .into_any_element()
    }

    /// Everything an empty workspace offers, in the order the arrow keys
    /// walk it.
    pub(super) fn today_items(&self) -> Vec<TodayItem> {
        let mut items = Vec::new();
        let workspace = self
            .snap
            .canvas
            .as_ref()
            .filter(|c| c.workspace.day.is_none())
            .map(|c| c.workspace.title().to_owned());
        let day = workspace.is_none();
        // A name nobody chose says nothing to start from.
        let named = workspace.filter(|n| !n.starts_with("New workspace"));
        if day {
            items.extend(
                self.places_waiting()
                    .into_iter()
                    .take(4)
                    .map(TodayItem::Task),
            );
            items.extend(self.continue_list().into_iter().map(TodayItem::Continue));
        }
        let starts = match named {
            Some(name) => vec![
                Start {
                    kind: StartKind::Search,
                    text: format!("Search for {name}").into(),
                },
                Start {
                    kind: StartKind::Ask,
                    text: format!("What should I know about {name}?").into(),
                },
                Start {
                    kind: StartKind::Note,
                    text: format!("Notes on {name}").into(),
                },
            ],
            None => vec![
                Start {
                    kind: StartKind::Ask,
                    text: "Best espresso machine under $300?".into(),
                },
                Start {
                    kind: StartKind::Search,
                    text: "Weekend in Lisbon in March".into(),
                },
                Start {
                    kind: StartKind::Open,
                    text: "wikipedia.org".into(),
                },
            ],
        };
        items.extend(starts.into_iter().map(TodayItem::Start));
        items
    }

    /// Takes one of an empty workspace's offers.
    pub(super) fn take_item(
        &mut self,
        item: TodayItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field.tile = None;
        match item {
            TodayItem::Task(id) => {
                self.place_intent(super::places::PlaceIntent::OpenTask(id), window, cx)
            }
            TodayItem::Continue(w) => self.switch_workspace(w, window, cx),
            TodayItem::Start(start) => self.take_start(&start, window, cx),
        }
    }

    fn take_start(&mut self, start: &Start, window: &mut Window, cx: &mut Context<Self>) {
        match start.kind {
            StartKind::Note => self.new_note(start.text.to_string(), window, cx),
            _ => self.type_in_field(&start.text, window, cx),
        }
    }

    /// The open card's mark and address, as the field shows it at rest: the
    /// site plain, the rest of the address quieter.
    fn address_of(&self, id: CardId) -> Option<(Glyph, SharedString, SharedString)> {
        let card = self.card(id)?;
        let page = matches!(card.kind, CardKind::Page(_));
        let b = self.board.borrow();
        let site = b.faces.get(&id).and_then(|f| f.site.clone());
        let glyph = b
            .icon(id, site.as_deref())
            .map(Glyph::Image)
            .unwrap_or_else(|| card_icon(card.kind).into());
        let url = self
            .info
            .get(&id)
            .map(|i| i.url.clone())
            .unwrap_or_default();
        let plain = || Some((glyph.clone(), card.title.clone().into(), "".into()));
        if !page {
            return plain();
        }
        let Some(pretty) = super::view::pretty_url(&url) else {
            return plain();
        };
        let cut = pretty.find('/').unwrap_or(pretty.len());
        let (host, rest) = pretty.split_at(cut);
        Some((glyph, host.to_owned().into(), rest.to_owned().into()))
    }
}

/// Height of the field at rest.
pub(super) const FIELD_H: f32 = measure::BAR;

/// The room the field leaves on each side of it for the buttons beside it,
/// the same in every place so it never changes width between them.
pub(super) fn room(sidebar_hidden: bool, chrome: Chrome) -> f32 {
    let mac = chrome == Chrome::Mac;
    // An open page's buttons: show sidebar, canvas, back, forward, reload.
    let lead = if sidebar_hidden && mac { 78. } else { 8. };
    let left: f32 = lead + if sidebar_hidden { 26. } else { 0. } + 114.;
    // Record and Grab at the right, and the window's own buttons.
    let caption = if mac { 8. } else { 138. };
    let right = caption + 132.;
    // The corner standing in for a hidden sidebar on the canvas.
    let corner = if sidebar_hidden { 80. + 120. } else { 0. };
    left.max(right).max(corner) + space::S12.as_f32()
}

/// A suggestion's mark on a small quiet tile: the site's picture, or a
/// glyph in the secondary tone.
pub(super) fn row_tile(glyph: Glyph, look: &zephium_ui::Look) -> AnyElement {
    let p = look.palette;
    let tile = div()
        .flex_none()
        .size(px(26.))
        .rounded(radius::CONTROL)
        .flex()
        .items_center()
        .justify_center();
    match glyph {
        Glyph::Image(image) => tile
            .bg(if look.is_dark() {
                p.control.fill
            } else {
                p.surface.content
            })
            .border_1()
            .border_color(p.separator)
            .child(Glyph::Image(image).render(px(16.), p.text.primary))
            .into_any_element(),
        glyph => tile
            .bg(p.control.fill)
            .child(glyph.render(px(14.), p.text.secondary))
            .into_any_element(),
    }
}

impl Shell {
    /// Workspaces worth going back to from an empty Today, latest first.
    pub(super) fn continue_list(&self) -> Vec<WorkspaceId> {
        let mut list: Vec<_> = self
            .snap
            .active
            .iter()
            .filter(|w| Some(w.id) != self.workspace())
            .map(|w| (w.changed, w.id))
            .collect();
        list.sort_by(|a, b| b.cmp(a));
        list.into_iter()
            .map(|(_, id)| id)
            .filter(|id| !self.peek(*id).cards.is_empty())
            .take(3)
            .collect()
    }

    fn continue_tiles(
        &self,
        list: &[(usize, WorkspaceId)],
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let gap = 12.;
        let tile_w = ((width - gap * 2.) / 3.).floor();
        let tiles = list.iter().map(|&(i, w)| {
            let peek = self.peek(w);
            let lit = self.field.tile == Some(i);
            let count = match peek.cards.len() {
                1 => "1 card".to_string(),
                n => format!("{n} cards"),
            };
            let cards = peek.cards.clone();
            div()
                .id(("continue", w))
                .role(gpui::Role::Button)
                .aria_label(SharedString::from(peek.name.clone()))
                .w(px(tile_w))
                .flex()
                .flex_col()
                .rounded(radius::WINDOW)
                .bg(if look.is_dark() {
                    p.surface.content
                } else {
                    p.surface.overlay
                })
                .border_1()
                .border_color(p.separator)
                .overflow_hidden()
                .shadow(look.depth(if lit {
                    Elevation::Popover
                } else {
                    Elevation::Flat
                }))
                .when(lit, |el| el.shadow(look.focus_ring()))
                .cursor_pointer()
                .hover(move |s| s.border_color(p.control.border))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.field.tile = None;
                    this.switch_workspace(w, window, cx);
                }))
                .child(
                    div()
                        .h(px((tile_w * 0.56).round()))
                        .bg(if look.is_dark() {
                            p.control.fill
                        } else {
                            p.surface.canvas
                        })
                        .border_b_1()
                        .border_color(p.separator)
                        .child(
                            gpui::canvas(
                                |_, _, _| {},
                                move |area, _, window, cx| {
                                    super::side::paint_cover(area, &cards, &look, window, cx)
                                },
                            )
                            .size_full(),
                        ),
                )
                .child(
                    div()
                        .px(px(14.))
                        .py(px(11.))
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap(space::S6)
                        .child(
                            div()
                                .min_w_0()
                                .one_line()
                                .text_step(text::BODY)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text.primary)
                                .child(peek.name.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_step(text::CALLOUT)
                                .text_color(p.text.tertiary)
                                .child(count),
                        ),
                )
        });
        div().flex().gap(px(gap)).children(tiles).into_any_element()
    }
}

/// One offer of an empty workspace.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum TodayItem {
    Task(u64),
    Continue(WorkspaceId),
    Start(Start),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Start {
    kind: StartKind,
    text: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum StartKind {
    Ask,
    Search,
    Open,
    Note,
}

fn path_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .map(|u| u.path().trim_end_matches('/').to_owned())
        .unwrap_or_default()
}

pub fn card_icon(kind: CardKind) -> IconName {
    match kind {
        CardKind::Search(_) | CardKind::Page(_) => IconName::Globe,
        CardKind::Note(_) => IconName::Note,
        CardKind::Image(_) => IconName::Image,
        CardKind::File(_) => IconName::File,
    }
}

/// The day, as a person says it.
fn today_line() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let days = now.div_euclid(86_400);
    let (y, m, d) = civil(days);
    let weekday = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ][days.rem_euclid(7) as usize];
    let month = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ][(m - 1) as usize];
    let _ = y;
    format!("{weekday}, {d} {month}")
}

/// Days since 1970-01-01 to a calendar date.
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
