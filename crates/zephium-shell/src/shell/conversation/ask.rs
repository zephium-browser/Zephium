//! What one says to one's agent beside the canvas or a page, what goes along
//! with it, and what becomes of it. How the place looks is in `place`.

use std::collections::HashSet;

use gpui::{
    Anchor, AnyElement, AppContext as _, ClipboardItem, Context, Entity, Focusable as _,
    IntoElement, KeyDownEvent, SharedString, Subscription, Window,
};
use zephium_host::cards::runs::{self as runs, RunAsk, Selection};
use zephium_host::page_tools::{self, PageAsk, PageKind};
use zephium_ui::movement::Opening;
use zephium_ui::parts::composer::Along;
use zephium_ui::parts::inline::{InputEvent, TextareaState};
use zephium_ui::parts::{Body, Button, Lead, Menu, MenuItem, Opens};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::size;

use super::dialogue::TalkIntent;
use super::told::Seen;
use crate::model::{self as m, CardId, CardKind, ResourceId};
use crate::shell::answer::{self, AnswerIntent, RunIntent};
use crate::shell::places::Need;
use crate::shell::status::RunLine;
use crate::shell::{creature, Place, Shell};

/// So many things go along with one question.
const MOST: usize = 8;
const OWN_WORDS: &str = "Or say it in your own words";
const OTHERWISE: &str = "Or say what should be different";
const OF_THIS: &str = "Ask about this page";

/// What a conversation could begin with.
pub(super) struct Begins {
    /// What is open or chosen, and where it is from.
    pub name: SharedString,
    pub line: SharedString,
    pub asks: Vec<&'static str>,
    /// Who could be put to work on it.
    pub works: Option<zephium_host::cards::outside::protocol::Provider>,
}

pub(in crate::shell) struct Speech {
    /// The creature, while there is nothing else here.
    pub home: Option<gpui::Entity<crate::shell::creature::Creature>>,
    line: Option<(Entity<TextareaState>, Subscription)>,
    /// What the conversation was last told.
    pub(super) seen: Option<Seen>,
    /// Cards the words name, by what stands behind the @.
    pub(in crate::shell) mentions: Vec<(CardId, String)>,
    /// What is chosen or open and was left out.
    left_out: HashSet<CardId>,
    /// What was typed last, to have it again.
    last: String,
    /// What they asked is asked in other words. It follows what came before
    /// that, not what came of it.
    instead: Option<ResourceId>,
    /// What the field says it is for, while nothing is written.
    says: SharedString,
    /// The field has room for what goes with the words.
    pub(super) grows: Opening,
    /// What waits for a yes hangs from the field.
    pub(super) hangs: Opening,
    /// That, also while it goes back.
    pub(super) need: Option<Need>,
    /// What is pointed at in the conversation, wherever it stands.
    pub(super) pointed: Option<CardId>,
    /// What the pointer is on, on the canvas.
    pub(super) over: Option<zephium_canvas::model::Id>,
    /// An answer came while the chat was closed.
    pub(in crate::shell) found: bool,
}

impl Default for Speech {
    fn default() -> Self {
        Self {
            home: None,
            line: None,
            seen: None,
            mentions: vec![],
            left_out: HashSet::new(),
            last: String::new(),
            instead: None,
            says: SharedString::default(),
            grows: Opening::fold(),
            hangs: Opening::fold(),
            need: None,
            pointed: None,
            over: None,
            found: false,
        }
    }
}

impl Speech {
    pub(super) fn field(&self) -> Option<&Entity<TextareaState>> {
        self.line.as_ref().map(|(line, _)| line)
    }

    #[cfg(test)]
    pub(super) fn line(&self) -> Option<Entity<TextareaState>> {
        self.line.as_ref().map(|(line, _)| line.clone())
    }
}

impl Shell {
    /// The field is there as long as the agent's place is.
    pub(in crate::shell) fn keep_speaking(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextareaState> {
        if let Some((line, _)) = &self.companion.line {
            return line.clone();
        }
        let line = cx.new(|cx| {
            TextareaState::new(w, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
                .placeholder(creature::ask())
        });
        let sub = cx.subscribe_in(&line, w, |s, _, event: &InputEvent, w, cx| match event {
            InputEvent::PressEnter { .. } => s.converse(None, w, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        self.companion.line = Some((line.clone(), sub));
        line
    }

    /// The field says what it is for: anything, the page in front, or their
    /// answer.
    pub(in crate::shell) fn keep_asking(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let dialogue = self.dialogue.read(cx);
        let front = dialogue.runs().next().and_then(|run| dialogue.came(run));
        let asks =
            front.is_some_and(|(_, came)| came.asks.as_ref().is_some_and(|asks| asks.waits()));
        let says: SharedString = if self.flow.stop.is_some() {
            OTHERWISE.into()
        } else if asks {
            OWN_WORDS.into()
        } else if self.page_along().is_some() {
            OF_THIS.into()
        } else {
            creature::ask()
        };
        if self.companion.says == says {
            return;
        }
        self.companion.says = says.clone();
        if let Some((line, _)) = &self.companion.line {
            line.update(cx, |line, cx| line.set_placeholder(says, w, cx));
        }
    }

    /// Puts the keyboard into the field.
    pub(in crate::shell) fn speak_here(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((line, _)) = &self.companion.line {
            line.update(cx, |line, cx| line.focus(w, cx));
        }
    }

    pub(in crate::shell) fn speaks_here(&self, w: &Window, cx: &gpui::App) -> bool {
        let line = self.companion.line.as_ref();
        line.is_some_and(|(line, _)| line.focus_handle(cx).is_focused(w))
            || self.picks_beside() && self.choosing(w, cx)
    }

    pub(in crate::shell) fn typed_here(&self, cx: &gpui::App) -> String {
        let line = self.companion.line.as_ref();
        line.map_or_else(String::new, |(line, _)| {
            line.read(cx).value().trim().to_owned()
        })
    }

    pub(in crate::shell) fn write_here(
        &mut self,
        words: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let line = self.keep_speaking(w, cx);
        line.update(cx, |line, cx| {
            line.set_value(words.to_owned(), w, cx);
            line.focus(w, cx);
        });
    }

    /// What was typed is on its way.
    pub(in crate::shell) fn sent_here(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.companion.mentions.clear();
        self.companion.instead = None;
        self.write_here("", w, cx);
    }

    /// The page in front, unless it was left out.
    pub(super) fn page_along(&self) -> Option<CardId> {
        let page = self.open_page_id()?;
        let kept = self.store.state.canvas.bindings.cards.contains_key(&page);
        (kept && self.front.talk.is_some() && !self.companion.left_out.contains(&page))
            .then_some(page)
    }

    /// What is chosen on the canvas and was not left out.
    pub(super) fn chosen_along(&self, cx: &gpui::App) -> Vec<CardId> {
        if self.place != Place::Canvas || self.places.open.is_some() {
            return vec![];
        }
        let mut chosen = self.canvas_selection(cx);
        chosen.retain(|id| !self.companion.left_out.contains(id));
        chosen.truncate(MOST);
        chosen
    }

    /// The words with a number for every card they name, and those cards
    /// after `ids`. A title is a page's text. Only a neutral number may enter
    /// what is asked, even where the person chose that title.
    pub(in crate::shell) fn named(&self, mut words: String, ids: &mut Vec<CardId>) -> String {
        for (card, name) in &self.companion.mentions {
            let said = format!("@{name}");
            if words.contains(&said) && !ids.contains(card) && ids.len() < MOST {
                words = words.replace(&said, &format!("@{}", ids.len() + 1));
                ids.push(*card);
            }
        }
        words
    }

    /// Something is said to the agent: typed here where there are no words
    /// given, or spoken. Everything that is said to it goes this way. It is
    /// asked of the page in front, or asked on from what was answered last.
    /// What still works goes on: whether these words belong to that is known
    /// once they were read.
    pub(in crate::shell) fn converse(
        &mut self,
        spoken: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let typed = spoken.is_none();
        let words = spoken.clone().unwrap_or_else(|| self.typed_here(cx));
        if words.is_empty() {
            return;
        }
        if self.store.link.private {
            return self.notice("Agents are off in private windows.", cx);
        }
        if words.len() > runs::MOST_WORDS {
            return self.notice(crate::shell::connect::agent::TOO_LONG, cx);
        }
        if let Some(handed) = self.hands_on(&words) {
            if typed {
                self.sent_here(w, cx);
            }
            return self.give_over(handed, w, cx);
        }
        if self.connected.workflow.busy() {
            return self.notice("Finish the current run first.", cx);
        }
        if typed {
            self.companion.last = words.clone();
        }
        if self.companion.instead.is_none() && self.replies(&words, w, cx) {
            if typed {
                self.sent_here(w, cx);
            }
            return;
        }
        if self.companion.instead.is_none() && self.instead_of_yes(&words, cx) {
            if typed {
                self.sent_here(w, cx);
            }
            return;
        }
        if self.page_along().is_some() {
            return self.submit_talk(spoken, w, cx);
        }
        let mut ids = self.chosen_along(cx);
        let words = self.named(words, &mut ids);
        let before = self.answer_before(cx);
        self.dialogue.update(cx, |d, _| d.go_on());
        ids.extend(before);
        let bindings = &self.store.state.canvas.bindings;
        let about = ids.into_iter().filter_map(|card| {
            Some(Selection {
                card,
                changed: *bindings.cards.get(&card)?,
                quote: None,
            })
        });
        let about = about.collect();
        self.begin_agent(words, None, (about, typed, true), w, cx);
        if typed {
            self.sent_here(w, cx);
        }
        cx.notify();
    }

    /// What they say while it waits for their yes is no yes: that step is
    /// dropped, and it goes on with their words.
    fn instead_of_yes(&mut self, words: &str, cx: &mut Context<Self>) -> bool {
        let entries = &self.store.state.runs.entries;
        let waits = |key: &runs::Key| {
            entries
                .get(&key.run)
                .is_some_and(|row| row.permission.is_some())
        };
        let Some(key) = self.works_here(cx).find(waits) else {
            return false;
        };
        let words = words.to_owned();
        let said = words.clone().into();
        self.dialogue.update(cx, |d, _| d.say_more(key.run, said));
        self.then(
            m::Ask::Run(RunAsk::Steer(key, words.clone())),
            move |s, done, w, cx| {
                if done.is_none() {
                    s.dialogue.update(cx, |d, _| d.unsay(key.run, &words));
                    s.write_here(&words, w, cx);
                }
            },
        );
        cx.notify();
        true
    }

    /// What works in the conversation in front, the one asked last first.
    pub(super) fn works_here(&self, cx: &gpui::App) -> impl Iterator<Item = runs::Key> {
        let entries = &self.store.state.runs.entries;
        let all = self.dialogue.read(cx).runs();
        all.filter_map(|run| entries.get(&run).filter(|row| row.live))
            .map(|row| row.key)
    }

    /// Stops one of them. The others go on.
    pub(super) fn stop_here(&mut self, key: runs::Key, w: &mut Window, cx: &mut Context<Self>) {
        let agent = &self.connected.agent;
        if agent.key == Some(key) {
            return self.run_intent(RunIntent::Stop(agent.serial()), w, cx);
        }
        self.enqueue(m::Ask::Run(RunAsk::Pause(key)));
    }

    /// The answer a new question goes on from: the last one in the
    /// conversation in front.
    pub(in crate::shell) fn answer_before(&self, cx: &gpui::App) -> Option<CardId> {
        let dialogue = self.dialogue.read(cx);
        let mut all = dialogue.runs();
        if let Some(instead) = self.companion.instead {
            all.find(|run| *run == instead);
        }
        let bindings = &self.store.state.canvas.bindings.cards;
        all.filter_map(|run| self.store.state.runs.entries.get(&run))
            .find(|row| row.state == zephium_core::product::TaskState::Done)?
            .answer
            .filter(|card| bindings.contains_key(card))
    }

    /// What a person does in the conversation.
    pub(in crate::shell) fn talk_intent(
        &mut self,
        intent: &TalkIntent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use TalkIntent as T;
        match intent {
            T::Load(run) => {
                if let Some(key) = self.run_key(*run)
                    && !self.store.state.runs.entries.contains_key(run)
                {
                    let ask = m::Ask::Run(RunAsk::Inspect(key));
                    self.track(self.store.link.ask(ask), true, None);
                }
            }
            T::Thing(card, url, goes) => self.thing_named((*card, url.as_ref()), *goes, w, cx),
            T::Leave => self.point_at(None, cx),
            T::Cite(run, n, goes) => self.go_to_passage(*run, *n, *goes, w, cx),
            T::Link(run, url) => {
                let origin = self
                    .store
                    .state
                    .runs
                    .entries
                    .get(run)
                    .and_then(|r| r.answer);
                let origin = origin.map_or(m::Origin::Field, m::Origin::Card);
                self.open_page(url.clone(), origin);
            }
            T::Reply(run, words) => {
                if let Some(key) = self.run_key(*run) {
                    self.reply_to(key, words.clone(), w, cx);
                }
            }
            T::Show(run) => {
                if self.place != Place::Canvas {
                    self.go_back(w, cx)
                }
                if self.come_back(cx) && self.connected.agent.key.map(|k| k.run) == Some(*run) {
                    return self.face_answer(cx);
                }
                self.view_agent(*run, w, cx);
                self.connected.agent.face_soon();
            }
            T::Copy(run) => {
                if let Some(words) = self.answer_words(*run, cx) {
                    cx.write_to_clipboard(ClipboardItem::new_string(words));
                    self.confirmed("Answer copied", cx);
                }
            }
            T::Keep(run) => {
                let answer = self.answer_card(*run, cx);
                if let (Some(card), Some(words)) = (answer, self.answer_words(*run, cx)) {
                    self.enqueue(m::Ask::KeepNote(card, words));
                }
            }
            T::Kept(note) => self.open_kept(*note, w, cx),
            T::Task(run) => {
                let asked = self.dialogue.read(cx).came(*run).map(|(asked, _)| asked);
                if let (Some(asked), Some(card)) = (asked, self.answer_card(*run, cx)) {
                    cx.emit(AnswerIntent::Task(card, asked.to_string()));
                }
            }
            // It never got through, so it is asked again with what is here now.
            T::Help(RunIntent::TryAgain(_)) if self.connected.agent.key.is_none() => {
                let words = self.connected.agent.words.clone();
                self.set_run(None, w, cx);
                self.write_here(&words, w, cx);
                self.converse(None, w, cx);
            }
            T::Help(intent) => self.run_intent(intent.clone(), w, cx),
            T::GoOn(run) => {
                let row = self.store.state.runs.entries.get(run);
                let Some((key, words)) = row.map(|row| (row.key, row.words.clone())) else {
                    return;
                };
                if !self.is_talk(*run) {
                    self.view_agent(*run, w, cx);
                }
                self.start_agent(words, Some(key), w, cx);
            }
            T::Stop(run) => {
                if let Some(key) = self.run_key(*run) {
                    self.stop_here(key, w, cx);
                }
            }
            T::Change(run) => {
                let asked = self.dialogue.read(cx).came(*run).map(|(asked, _)| asked);
                let Some(asked) = asked.map(ToString::to_string) else {
                    return;
                };
                self.write_here(&asked, w, cx);
                self.companion.instead = Some(*run);
            }
        }
        cx.notify();
    }

    fn answer_card(&self, run: ResourceId, cx: &gpui::App) -> Option<CardId> {
        let (_, came) = self.dialogue.read(cx).came(run)?;
        came.view.as_ref().map(|v| v.card)
    }

    /// An answer as one takes it along, with the page it was asked beside.
    fn answer_words(&self, run: ResourceId, cx: &gpui::App) -> Option<String> {
        let (_, came) = self.dialogue.read(cx).came(run)?;
        let view = came.view.as_ref()?;
        let mut words = view.kept();
        let page = self.thread_page(run);
        let source = page.and_then(|page| view.sources.iter().rev().find(|s| s.card == Some(page)));
        if let Some((source, url)) = source.and_then(|s| Some((s, s.url.as_ref()?))) {
            let title = source.title.clone();
            let title = match self.card(page?) {
                Some(card) if !card.title.trim().is_empty() => card.title.clone().into(),
                _ => title,
            };
            words.push_str(&format!("\n\n{title}\n{url}"));
        }
        Some(words)
    }

    /// The menu of who answers is open, and was opened from here.
    pub(super) fn picks_beside(&self) -> bool {
        self.field.models.open && self.field.models.beside
    }

    /// The menu goes with the place it was opened from.
    pub(in crate::shell) fn keep_picking(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picks_beside() && !self.aside_out() {
            self.close_models(w, cx);
        }
    }

    pub(super) fn put_models_away(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picks_beside() {
            self.close_models(w, cx);
        }
    }

    pub(super) fn talk_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.picks_beside() {
            return self.models_key(e, w, cx);
        }
        let key = e.keystroke.key.as_str();
        if e.keystroke.modifiers.modified() {
            return;
        }
        let words = self.typed_here(cx);
        if key == "tab"
            && let Some((id, _)) = self.mention_choices(&words).first()
        {
            self.add_mention(*id, w, cx);
            return cx.stop_propagation();
        }
        if key == "up" && words.is_empty() {
            let mut last = self.companion.last.clone();
            if last.is_empty() {
                let dialogue = self.dialogue.read(cx);
                let said = dialogue.runs().next().and_then(|run| dialogue.came(run));
                last = said.map_or(last, |(asked, _)| asked.to_string());
            }
            if !last.is_empty() {
                self.write_here(&last, w, cx);
                cx.stop_propagation();
            }
        }
    }

    pub(super) fn mention_choices(&self, words: &str) -> Vec<(CardId, String)> {
        let Some((before, after)) = words.rsplit_once('@') else {
            return vec![];
        };
        if !before.is_empty() && !before.ends_with(char::is_whitespace)
            || after.len() > 100
            || after.ends_with(char::is_whitespace)
        {
            return vec![];
        }
        let filter = after.to_lowercase();
        let page = self.open_page_id();
        self.cards()
            .iter()
            .filter(|c| {
                Some(c.id) != page
                    && matches!(
                        c.kind,
                        CardKind::Page(_) | CardKind::Note(_) | CardKind::Task(_)
                    )
                    && !c.title.is_empty()
                    && c.title.to_lowercase().contains(&filter)
            })
            .take(5)
            .map(|c| (c.id, answer::short(&c.title, 60).to_string()))
            .collect()
    }

    pub(super) fn add_mention(&mut self, id: CardId, w: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.card(id) else { return };
        let other_page = matches!(card.kind, CardKind::Page(_)) && self.open_page_id().is_some();
        let name = answer::short(&card.title, 60).to_string();
        let words = self.typed_here(cx);
        let Some((before, _)) = words.rsplit_once('@') else {
            return;
        };
        let mentions = &mut self.companion.mentions;
        mentions.retain(|(card, n)| *card != id && before.contains(&format!("@{n}")));
        if mentions.len() >= MOST {
            return self.notice("Choose up to eight references.", cx);
        }
        if mentions.iter().any(|(_, n)| *n == name) {
            return self.notice("These cards have the same name. Choose just one.", cx);
        }
        if other_page && let Some(talk) = &mut self.front.talk {
            if (mentions.iter()).any(|(other, _)| Some(*other) == talk.compare) {
                return self.notice("Compare with one other page at a time.", cx);
            }
            talk.compare = Some(id);
            self.canvas.update(cx, |_, cx| cx.notify());
        }
        mentions.push((id, name.clone()));
        let next = format!("{before}@{name} ");
        self.write_here(&next, w, cx);
    }

    /// What a page is called where its site is told otherwise.
    pub(super) fn called(&self, card: CardId, title: &str) -> String {
        let url = self.card_url(card).unwrap_or_default();
        if let Some(name) = page_tools::repository(&url) {
            return name.to_owned();
        }
        let host = url::Url::parse(&url).ok();
        let host = host.as_ref().and_then(|url| url.host_str());
        zephium_core::item::title_without_site(title, host.unwrap_or_default()).to_owned()
    }

    /// How a card is known where it goes along.
    pub(super) fn known_as(&self, card: CardId) -> Option<(Lead, String)> {
        let kind = &self.card(card)?.kind;
        let board = self.board.borrow();
        let face = board.faces.get(&card);
        let title = face.map_or_else(String::new, |f| f.title.to_string());
        let title = match title.trim() {
            "" if matches!(kind, CardKind::Page(_)) => "Untitled page".to_owned(),
            "" => "A note".to_owned(),
            title => self.called(card, title),
        };
        let site = face.and_then(|f| f.site.as_deref());
        let sign = crate::shell::field::card_sign(kind);
        let lead = match kind {
            CardKind::Page(_) => board
                .icon(card, site)
                .map_or(Lead::Sign(sign), Lead::Picture),
            _ => Lead::Sign(sign),
        };
        Some((lead, title))
    }

    pub(super) fn talk_along(&self, writes: bool, cx: &Context<Self>) -> Vec<AnyElement> {
        // That the page goes along the field says by itself.
        let page = self.page_along().filter(|_| writes);
        let mut ids: Vec<CardId> = page.into_iter().collect();
        ids.extend(self.chosen_along(cx));
        let each = ids.into_iter().filter_map(|id| {
            let (lead, name) = self.known_as(id)?;
            let el_id = zephium_ui::element_id(b"alng", u128::from_be_bytes(id.bytes()));
            let along =
                Along::new(el_id, lead, &name).on_leave(self.on_shell(cx, move |s, w, cx| {
                    s.companion.left_out.insert(id);
                    s.speak_here(w, cx);
                    cx.notify();
                }));
            Some(along.into_any_element())
        });
        each.collect()
    }

    /// What was left out goes along again once it is chosen or opened anew.
    pub(super) fn forget_left_out(&mut self, cx: &gpui::App) {
        if self.companion.left_out.is_empty() {
            return;
        }
        let page = self.open_page_id();
        let chosen = self.canvas_selection(cx);
        let there = |id: &CardId| Some(*id) == page || chosen.contains(id);
        self.companion.left_out.retain(there);
    }

    pub(super) fn can_add(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut items = vec![];
        let page = self.open_page_id();
        if let Some(page) = page.filter(|p| self.companion.left_out.contains(p)) {
            items.push(
                MenuItem::new("add-page", "This page").on_press(self.on_shell(
                    cx,
                    move |s, w, cx| {
                        s.companion.left_out.remove(&page);
                        s.speak_here(w, cx);
                        cx.notify();
                    },
                )),
            );
        }
        items.push(
            MenuItem::new("add-card", "Something from the canvas").on_press(self.on_shell(
                cx,
                |s, w, cx| {
                    let words = s.typed_here(cx);
                    let next = match words.is_empty() {
                        true => "@".to_owned(),
                        false => format!("{words} @"),
                    };
                    s.write_here(&next, w, cx);
                },
            )),
        );
        if page.is_none() && self.place == Place::Canvas {
            items.push(
                MenuItem::new("add-file", "A file…")
                    .on_press(self.on_shell(cx, |s, w, cx| s.give_files(w, cx))),
            );
        }
        Opens::new(
            "talk-add",
            |_, key| {
                Button::icon("talk-add-button", Sign::Add, "Add something")
                    .on_press(move |w, cx| key(w, cx))
            },
            Body::Menu(Menu::new("talk-add-menu", size::menu_wide()).group(items)),
        )
        .anchor(Anchor::BottomLeft)
        .into_any_element()
    }

    /// A file lies on the canvas from then on, where it can be asked about.
    fn give_files(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add".into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = this.update_in(cx, |s, w, cx| {
                    let at = s.well().center();
                    s.drop_files(paths, at, w, cx);
                });
            }
        })
        .detach();
    }

    /// Why nothing can be asked of the page in front, or not yet.
    pub(super) fn page_says(&self) -> Option<&'static str> {
        let page = self.open_page_id()?;
        let talk = self.front.talk.as_ref()?;
        let tools = &self.front.tools;
        let stopped = self.page_state(page).is_some_and(|p| p.failed || p.gone);
        let about = tools.about.as_ref();
        if self.store.link.private {
            Some("Agents are off in private windows. You can still find text on this page.")
        } else if !self.store.state.canvas.bindings.cards.contains_key(&page) {
            Some("This app has no workspace card. Open the page in a workspace to ask about it.")
        } else if stopped {
            Some("This page stopped. Copy its link or reload it to ask a question.")
        } else if self.companion.left_out.contains(&page) {
            None
        } else if about.is_some_and(|a| a.failure.is_some()) {
            Some("Couldn’t read this page. You can paste a passage below.")
        } else if about.is_some_and(|a| !a.readable) {
            let address = self.page_address(page);
            Some(
                match address.is_some_and(|u| u.to_lowercase().contains(".pdf")) {
                    true => "This PDF has no readable text. Paste a passage to ask about it.",
                    false => "No readable text here. Paste a passage to ask about it.",
                },
            )
        } else if tools.epoch == 0 && self.page_state(page).is_some_and(|p| !p.loading) {
            Some("This page isn’t ready to read. You can still copy its link.")
        } else if about.is_none() {
            talk.reads_long().then_some("Reading the page…")
        } else if talk.changed && !self.turns(page).is_empty() {
            Some("The page changed. New questions use this page.")
        } else {
            None
        }
    }

    /// What is open or chosen now, and what a person may well want of it.
    /// Known from the thing itself, without asking anybody.
    pub(super) fn begins_with(&self, cx: &gpui::App) -> Option<Begins> {
        let begins = self.connected.agent.start.is_some();
        if begins || self.works_here(cx).next().is_some() || !self.typed_here(cx).is_empty() {
            return None;
        }
        let site = |card: CardId| {
            let url = self.card_url(card)?;
            Some((crate::media::site_name(&url)?, url))
        };
        if let Some(page) = self.page_along() {
            let about = self.front.tools.about.as_ref()?;
            if about.marked.is_some() || !about.readable {
                return None;
            }
            let (_, name) = self.known_as(page)?;
            let (site, url) = site(page)?;
            let kind = about.kind;
            let asks = match page_tools::is_document(&url) {
                true => page_tools::OF_A_DOCUMENT,
                false => page_tools::questions(kind),
            };
            // What cannot be started here is not offered.
            let works = self.working.installed.first().cloned();
            let works = works.filter(|_| kind == Some(PageKind::Repository));
            let most = if works.is_some() { 1 } else { asks.len() };
            return (!asks.is_empty()).then(|| Begins {
                name: name.into(),
                line: site.into(),
                asks: asks[..most].to_vec(),
                works,
            });
        }
        let chosen = self.chosen_along(cx);
        let kinds: Vec<_> = chosen
            .iter()
            .map(|id| match self.card(*id).map(|c| &c.kind) {
                Some(CardKind::Note(_)) => Some(None),
                Some(CardKind::Page(_)) => Some(Some(site(*id))),
                _ => None,
            })
            .collect::<Option<_>>()?;
        let pages = kinds.iter().flatten().count();
        let notes = kinds.len() - pages;
        let (name, line, asks): (_, _, Vec<_>) = match (kinds.as_slice(), pages, notes) {
            ([Some(Some((site, url)))], ..) => {
                let (_, name) = self.known_as(chosen[0])?;
                let asks = match page_tools::is_document(url) {
                    true => page_tools::OF_A_DOCUMENT,
                    false => page_tools::questions(page_tools::kind_of(url)),
                };
                (name, site.clone(), asks.to_vec())
            }
            ([None], ..) => {
                let (_, name) = self.known_as(chosen[0])?;
                let asks = vec!["Make this clearer", "What did I leave out?"];
                (name, "Your note".into(), asks)
            }
            (_, 0, n) if n > 1 => {
                let asks = vec!["Bring these together", "Do they contradict each other?"];
                (format!("{n} notes"), "Chosen on the canvas".into(), asks)
            }
            (_, n, 0) if n > 1 => {
                let asks = vec!["Which one should I take?", "Compare these side by side"];
                (format!("{n} pages"), "Chosen on the canvas".into(), asks)
            }
            (_, n, _) if n > 0 => {
                let asks = vec!["What do these say to my notes?", "Bring these together"];
                let all = kinds.len();
                (format!("{all} things"), "Chosen on the canvas".into(), asks)
            }
            _ => return None,
        };
        (!asks.is_empty()).then(|| Begins {
            name: name.into(),
            line: line.into(),
            asks,
            works: None,
        })
    }

    /// Leads to what an answer rests on, or only marks it on the page.
    fn go_to_passage(
        &mut self,
        run: ResourceId,
        n: answer::Cite,
        goes: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let i = usize::from(n).wrapping_sub(1);
        let row = self.store.state.runs.entries.get(&run);
        let view = (self.dialogue.read(cx).came(run)).and_then(|(_, came)| came.view.clone());
        let found = row.and_then(|row| row.document.as_ref()).and_then(|doc| {
            let source = doc.sources.get(i)?;
            let (url, _) = source.page.as_ref()?;
            // Of a page it read as a whole only its own words can be found.
            let says = view.as_ref().and_then(|view| view.own_words(n));
            let words = says.unwrap_or(&source.text);
            let quote = words[..words.floor_char_boundary(2048)].to_owned();
            Some((source.card, url.clone(), quote))
        });
        // One that is no longer held says at least where it was.
        let found = found.or_else(|| {
            let source = view.as_ref()?.sources.get(i)?;
            Some((source.card?, source.url.clone()?.to_string(), String::new()))
        });
        let Some((card, url, quote)) = found else {
            return;
        };
        let page = self.open_page_id();
        if Some(card) == page {
            let current =
                crate::shell::page::talk::same_page(self.page_address(card).as_deref(), &url);
            if !current {
                if goes {
                    self.notice("This passage belongs to the previous page.", cx);
                }
                return;
            }
            let epoch = self.front.tools.epoch;
            self.ask_page(
                PageAsk::Passage {
                    quote,
                    scroll: goes,
                    epoch,
                },
                cx,
            );
        } else if goes && self.card(card).is_some() {
            self.open_card(card, w, cx)
        } else if goes {
            self.open_page(url, m::Origin::Field);
        }
    }

    /// How the face looks while the place is closed or open: what the agent is
    /// at, for anybody who only glances at it.
    pub(in crate::shell) fn face_state(&self) -> creature::State {
        use creature::State;
        if self.flow.stop.is_some() {
            return State::Asks;
        }
        let seen = |id| self.island.had == Some(id);
        let asks = |row: &std::sync::Arc<runs::RunView>| row.aside && row.waits_for().is_some();
        match self.run_line() {
            Some(RunLine::Asking { .. } | RunLine::Question { .. } | RunLine::NotSetUp { .. }) => {
                State::Asks
            }
            Some(RunLine::Starting { .. } | RunLine::Working { .. } | RunLine::Stopping) => {
                State::Reads
            }
            Some(RunLine::Done { id, .. }) if !seen(id) => State::Found,
            _ if self.store.state.runs.entries.values().any(asks) => State::Asks,
            _ if self.companion.found => State::Found,
            _ if !self.store.state.runs.active.is_empty() => State::Reads,
            _ => State::Rests,
        }
    }
}
