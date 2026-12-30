//! The place where one speaks with one's agent, beside the canvas or a page:
//! what was said above, one field at its foot, and between them what waits.

use std::collections::HashSet;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    deferred, div, Anchor, AnyElement, AppContext as _, ClipboardItem, Context, Entity,
    Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels,
    SharedString, Styled as _, Subscription, Window,
};
use zephium_host::cards::runs::{self as runs, RunAsk, Selection};
use zephium_host::page_tools::{self, PageAsk, PageKind};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::companion::Unsaid;
use zephium_ui::parts::composer::{Along, Composer};
use zephium_ui::parts::field::models::Models;
use zephium_ui::parts::inline::{self, InputEvent, TextareaState};
use zephium_ui::parts::{
    Body, Button, ButtonKind, ButtonSize, Lead, ListRow, Menu, MenuItem, Opens, Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Depth};

use super::dialogue::TalkIntent;
use super::told::Seen;
use crate::model::{self as m, CardId, CardKind, ResourceId};
use crate::shell::answer::{self, AnswerIntent, RunIntent};
use crate::shell::places::words;
use crate::shell::status::{RunLine, NOT_SET_UP_LONG};
use crate::shell::{creature, Chrome, Place, Shell};

/// So many things go along with one question.
const MOST: usize = 8;
/// So many conversations are listed, the latest first.
const EARLIER: usize = 14;

const OWN_WORDS: &str = "Or say it in your own words";

/// What a conversation could begin with.
struct Begins {
    /// What is open or chosen, and where it is from.
    name: SharedString,
    line: SharedString,
    asks: Vec<&'static str>,
    /// Who could be put to work on it.
    works: Option<zephium_host::cards::outside::protocol::Provider>,
}

#[derive(Default)]
pub(in crate::shell) struct Speech {
    opening: Option<Rc<Passage>>,
    line: Option<(Entity<TextareaState>, Subscription)>,
    /// What the conversation was last told.
    pub(super) seen: Option<Seen>,
    /// Cards the words name, by what stands behind the @.
    pub(in crate::shell) mentions: Vec<(CardId, String)>,
    /// What is chosen or open and was left out.
    left_out: HashSet<CardId>,
    /// What was typed last, to have it again.
    last: String,
    /// Where the earlier conversations are opened, for a check.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) earlier_at: crate::shell::check::Target,
    /// What they asked is asked in other words. It follows what came before
    /// that, not what came of it.
    instead: Option<ResourceId>,
    /// It asks them something in the conversation in front.
    asks: bool,
    /// An answer came while the chat was closed.
    pub(in crate::shell) found: bool,
}

pub(in crate::shell) enum PassageNotice {
    Unavailable,
    Open(Rc<Passage>),
}

pub(in crate::shell) struct Passage {
    source: CardId,
    url: String,
    quote: String,
}

const ELSEWHERE: &str = "This passage was on another page";

impl Speech {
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

    /// The field says what it is for: anything, or their answer.
    pub(in crate::shell) fn keep_asking(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let dialogue = self.dialogue.read(cx);
        let front = dialogue.runs().next().and_then(|run| dialogue.came(run));
        let asks =
            front.is_some_and(|(_, came)| came.asks.as_ref().is_some_and(|asks| asks.waits()));
        if std::mem::replace(&mut self.companion.asks, asks) == asks {
            return;
        }
        let says = if asks {
            OWN_WORDS.into()
        } else {
            creature::ask()
        };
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
    fn page_along(&self) -> Option<CardId> {
        let page = self.open_page_id()?;
        let kept = self.store.state.canvas.bindings.cards.contains_key(&page);
        (kept && self.front.talk.is_some() && !self.companion.left_out.contains(&page))
            .then_some(page)
    }

    /// What is chosen on the canvas and was not left out.
    fn chosen_along(&self, cx: &gpui::App) -> Vec<CardId> {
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

    /// What works in the conversation in front, the one asked last first.
    fn works_here(&self, cx: &gpui::App) -> impl Iterator<Item = runs::Key> {
        let entries = &self.store.state.runs.entries;
        let all = self.dialogue.read(cx).runs();
        all.filter_map(|run| entries.get(&run).filter(|row| row.live))
            .map(|row| row.key)
    }

    /// Stops one of them. The others go on.
    fn stop_here(&mut self, key: runs::Key, w: &mut Window, cx: &mut Context<Self>) {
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

    /// Brings a conversation of this workspace to the front, or a new one.
    pub(in crate::shell) fn talk_of(
        &mut self,
        first: Option<ResourceId>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // What never got through belongs to the one that is left.
        let agent = &self.connected.agent;
        if agent.start.is_none() && agent.key.is_none() && self.running.is_some() {
            self.set_run(None, w, cx);
            self.come_back(cx);
            self.restore_agent(w, cx);
        }
        self.dialogue.update(cx, |d, cx| d.bring(first, cx));
        self.companion.instead = None;
        self.speak_here(w, cx);
        cx.notify();
    }

    /// The earlier conversations of this workspace, by the day each of them
    /// was last spoken in.
    fn earlier(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let all = self.dialogue.read(cx).conversations();
        if all.iter().all(|one| one.shown) {
            return None;
        }
        let today = self.today();
        let mut days: Vec<(String, Vec<MenuItem>)> = vec![];
        for (n, one) in all.into_iter().take(EARLIER).enumerate() {
            let at = one.last.bytes().into_iter().take(6);
            let at = at.fold(0_i64, |ms, byte| ms << 8 | i64::from(byte));
            let at = jiff::Timestamp::from_millisecond(at).ok();
            let at = at.map(|at| at.to_zoned(jiff::tz::TimeZone::system()));
            let day = at.as_ref().and_then(words::local_date);
            let day = day.map_or_else(|| "Earlier".into(), |day| words::say_day(day, today));
            let time = at.map(|at| words::clock(at.hour() as u16 * 60 + at.minute() as u16));
            let first = one.first;
            let asked = one.asked.trim().to_owned();
            let mut item = MenuItem::new(("talk-of", n), asked)
                .on_press(self.on_shell(cx, move |s, w, cx| s.talk_of(Some(first), w, cx)));
            if one.shown {
                item = item.ticked();
            } else if let Some(time) = time {
                item = item.end(time);
            }
            match days.last_mut() {
                Some((known, items)) if *known == day => items.push(item),
                _ => days.push((day, vec![item])),
            }
        }
        let menu = Menu::new("talk-earlier-menu", size::menu_wide() * 1.4);
        let menu = days
            .into_iter()
            .fold(menu, |menu, (day, items)| menu.titled(day, items));
        let opens = {
            Opens::new(
                "talk-earlier",
                |open, key| {
                    Button::icon("talk-earlier-button", Sign::Clock, "Earlier conversations")
                        .on(open)
                        .on_press(move |w, cx| key(w, cx))
                },
                Body::Menu(menu),
            )
            .anchor(Anchor::TopRight)
        };
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let opens = crate::shell::check::locate(opens, self.companion.earlier_at.clone());
        Some(opens.into_any_element())
    }

    /// The menu of who answers is open, and was opened from here.
    fn picks_beside(&self) -> bool {
        self.field.models.open && self.field.models.beside
    }

    /// The menu goes with the place it was opened from.
    pub(in crate::shell) fn keep_picking(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picks_beside() && !self.aside_out() {
            self.close_models(w, cx);
        }
    }

    fn put_models_away(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picks_beside() {
            self.close_models(w, cx);
        }
    }

    /// What waits for the person here, with its answers. While the agent's
    /// place is open the island leaves this to it.
    pub(in crate::shell) fn waits_here(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // The same row as in the bell, in line with what is said here.
        if let Some(asks) = self.stop_row(cx) {
            return Some(div().mx(-space::s4()).child(asks).into_any_element());
        }
        let line = self.run_line()?;
        let says = match &line {
            RunLine::Asking { .. } => line.step(),
            RunLine::NotSetUp { .. } => NOT_SET_UP_LONG.into(),
            _ => return None,
        };
        let look = cx.look();
        let acts = self.run_actions(&line, cx);
        Some(
            div()
                .px(space::s8())
                .flex()
                .flex_col()
                .gap(space::s8())
                .child(
                    div()
                        .flex()
                        .gap(space::s8())
                        .child(creature::at_work(line.mark()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .step(text::title())
                                .text_color(look.ink.primary)
                                .child(says),
                        ),
                )
                .child(div().pl(size::icon_l() + space::s8()).child(acts))
                .into_any_element(),
        )
    }

    fn talk_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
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

    fn mention_choices(&self, words: &str) -> Vec<(CardId, String)> {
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

    fn add_mention(&mut self, id: CardId, w: &mut Window, cx: &mut Context<Self>) {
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
    fn known_as(&self, card: CardId) -> Option<(Lead, String)> {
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

    fn talk_along(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut ids: Vec<CardId> = self.page_along().into_iter().collect();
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
    fn forget_left_out(&mut self, cx: &gpui::App) {
        if self.companion.left_out.is_empty() {
            return;
        }
        let page = self.open_page_id();
        let chosen = self.canvas_selection(cx);
        let there = |id: &CardId| Some(*id) == page || chosen.contains(id);
        self.companion.left_out.retain(there);
    }

    fn can_add(&self, cx: &mut Context<Self>) -> AnyElement {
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

    /// Where words are written, and what else is said with them.
    fn composer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (line, _) = self.companion.line.as_ref()?;
        let words = line.read(cx).value().trim().to_owned();
        let agent = &self.connected.agent;
        let begins = agent.aside && agent.start.is_some();
        // Of several, each is stopped where it stands.
        let works = {
            let mut here = self.works_here(cx);
            here.next().filter(|_| here.next().is_none())
        };
        let end = if !words.is_empty() {
            Button::icon("talk-send", Sign::Send, "Send")
                .kind(ButtonKind::Main)
                .on_press(self.on_shell(cx, |s, w, cx| s.converse(None, w, cx)))
        } else if begins || works.is_some() {
            let serial = agent.serial();
            Button::icon("talk-stop", Sign::Stop, "Stop")
                .kind(ButtonKind::Usual)
                .on_press(self.on_shell(cx, move |s, w, cx| match works {
                    Some(key) if !begins => s.stop_here(key, w, cx),
                    _ => s.run_intent(RunIntent::Stop(serial), w, cx),
                }))
        } else {
            Button::icon("talk-aloud", Sign::Speak, "Speak")
                .on_press(self.on_shell(cx, |s, w, cx| s.toggle_voice(w, cx)))
        };
        let names = self.mention_choices(&words).into_iter().enumerate();
        let names = names.map(|(n, (id, name))| {
            ListRow::new(("talk-mention", n), name)
                .on_press(self.on_shell(cx, move |s, w, cx| s.add_mention(id, w, cx)))
                .into_any_element()
        });
        let names = names.collect();
        let written = div()
            .capture_key_down(cx.listener(Self::talk_key))
            .child(inline::composer(line, creature::ask()));
        Some(
            Composer {
                waits: vec![],
                along: self.talk_along(cx),
                names,
                words: written.into_any_element(),
                tools: vec![self.can_add(cx), self.model_choice(true, false, cx)],
                ends: vec![end.into_any_element()],
                bare: false,
            }
            .into_any_element(),
        )
    }

    /// The list of who can answer, over the field it was opened from.
    fn picks_here(&self, room: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.picks_beside() {
            return None;
        }
        let look = cx.look();
        let high = match self.without_models(cx).is_some() {
            true => Models::height_without(),
            false => Models::height(),
        };
        let panel = div()
            .id("talk-models")
            .h(high.min(room))
            .overflow_hidden()
            .occlude()
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
            .capture_key_down(cx.listener(Self::models_key))
            .on_mouse_down_out(cx.listener(|s, _, w, cx| s.put_models_away(w, cx)))
            .child(self.models_card(cx));
        let above = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_full()
            .pb(space::s8())
            .child(panel);
        Some(deferred(above).into_any_element())
    }

    /// Why nothing can be asked of the page in front, or not yet.
    fn page_says(&self) -> Option<&'static str> {
        let page = self.open_page_id()?;
        let talk = self.front.talk.as_ref()?;
        let tools = &self.front.tools;
        let state = self.page_state(page);
        let about = tools.about.as_ref();
        if self.store.link.private {
            Some("Agents are off in private windows. You can still find text on this page.")
        } else if !self.store.state.canvas.bindings.cards.contains_key(&page) {
            Some("This app has no workspace card. Open the page in a workspace to ask about it.")
        } else if state.is_some_and(|p| p.failed) {
            Some("This page couldn’t be opened. Check the address or reload it to ask a question.")
        } else if state.is_some_and(|p| p.gone) {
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
        } else if tools.epoch == 0 && state.is_some_and(|p| !p.loading) {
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
    fn begins_with(&self, cx: &gpui::App) -> Option<Begins> {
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

    /// How a conversation begins: who is here, what they have before them,
    /// and what one could say, at the side where one's own words stand.
    fn beginning(&self, begins: Begins, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let asks = begins.asks.into_iter().enumerate().map(|(n, asks)| {
            Unsaid::new(("talk-begin", n), asks)
                .on_press(self.on_shell(cx, move |s, w, cx| {
                    s.write_here(asks, w, cx);
                    s.converse(None, w, cx);
                }))
                .into_any_element()
        });
        let mut asks: Vec<_> = asks.collect();
        if let Some(to) = begins.works {
            let (_, who) = crate::shell::sessions::known(&to);
            asks.push(
                Unsaid::new("talk-work", format!("Give it to {who}"))
                    .on_press(self.on_shell(cx, move |s, w, cx| {
                        let handed = crate::shell::sessions::Handed {
                            to: to.clone(),
                            words: String::new(),
                            this: true,
                        };
                        s.give_over(handed, w, cx)
                    }))
                    .into_any_element(),
            );
        }
        let has = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .lines(2)
                    .step(text::title())
                    .text_color(look.ink.primary)
                    .child(begins.name),
            )
            .child(
                div()
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child(begins.line),
            );
        div()
            .flex()
            .flex_col()
            .gap(space::s24())
            .px(space::s8())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s12())
                    .child(creature::tile(creature::chosen(), size::control_l()))
                    .child(has),
            )
            .child(div().flex().flex_col().gap(space::s6()).children(asks))
            .into_any_element()
    }

    /// The words that are marked on the page, which a question would be about.
    fn marked_here(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.page_along()?;
        let marked = self.front.tools.about.as_ref()?.marked.as_ref()?;
        let look = cx.look();
        let watch = Button::new("watch-marked", "Watch this")
            .size(ButtonSize::Small)
            .on_press(self.on_shell(cx, |s, w, cx| {
                if let Some(id) = s.open_page_id() {
                    s.watch_card(id, "this changes", None, w, cx)
                }
            }));
        Some(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(space::s8())
                .px(space::s12())
                .py(space::s8())
                .rounded(radius::card())
                .bg(look.fill.quiet)
                .child(
                    div()
                        .step(text::body())
                        .text_color(look.ink.secondary)
                        .child(answer::short(marked, 240)),
                )
                .child(watch)
                .into_any_element(),
        )
    }

    /// All of it, in a place this large. Its first line leaves the face's
    /// place free.
    pub(in crate::shell) fn speaking_place(
        &mut self,
        room: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.forget_left_out(cx);
        let look = cx.look();
        let pad = space::s8();
        let empty = self.dialogue.read(cx).is_empty();
        let earlier = self.earlier(cx);
        let anew = (!empty).then(|| {
            Button::icon("talk-new", Sign::Add, "New conversation")
                .on_press(self.on_shell(cx, |s, w, cx| s.talk_of(None, w, cx)))
        });
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .h(size::field_bar())
            // On Windows the face stands above, beside the system's buttons.
            .when(self.chrome == Chrome::Mac, |el| {
                el.pr(size::control_m() + space::s12())
            })
            .children(earlier)
            .children(anew);
        let says = self.page_says().map(|words| {
            div()
                .px(space::s8())
                .step(text::body())
                .text_color(look.ink.secondary)
                .child(self.tr(words))
        });
        let marked = self.marked_here(cx);
        let waits = self.waits_here(cx);
        let can_ask = !self.store.link.private;
        let composer = can_ask.then(|| self.composer(cx)).flatten();
        let picks = self.picks_here(room.height - size::field_bar() * 3., cx);
        let above = match empty {
            true => div().flex_1().into_any_element(),
            false => div()
                .flex_1()
                .min_h_0()
                .px(space::s8())
                .child(
                    self.dialogue
                        .clone()
                        .cached(gpui::StyleRefinement::default().size_full()),
                )
                .into_any_element(),
        };
        // Only how it begins. Later the answer itself says what comes next.
        let begins = (empty && waits.is_none() && says.is_none())
            .then(|| self.begins_with(cx))
            .flatten();
        let begins = begins.map(|begins| self.beginning(begins, cx));
        let greets = (empty && says.is_some() && waits.is_none()).then(|| {
            let face = creature::tile(creature::chosen(), size::control_l());
            div().px(space::s8()).child(face)
        });
        div()
            .size_full()
            .px(pad)
            .pb(pad)
            .flex()
            .flex_col()
            .child(head)
            .child(above)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(space::s12())
                    .pt(space::s12())
                    .children(greets)
                    .children(says)
                    .children(begins)
                    .children(marked)
                    .children(waits)
                    .child(
                        div()
                            .relative()
                            .when(can_ask, |el| el.children(composer))
                            .children(picks),
                    ),
            )
            .into_any_element()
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
        let says = view.as_ref().and_then(|view| view.own_words(n));
        let found = row.and_then(|row| row.document.as_ref()).and_then(|doc| {
            let source = doc.sources.get(i)?;
            let (url, _) = source.page.as_ref()?;
            // Of a page it read as a whole only its own words can be found.
            let words = says.unwrap_or(&source.text);
            Some((Some(source.card), url.as_str(), words, source.entered))
        });
        // A saved answer can still carry the page's own words.
        let found = found.or_else(|| {
            let source = view.as_ref()?.sources.get(i)?;
            Some((
                source.card,
                source.url.as_deref().unwrap_or_default(),
                says.unwrap_or_default(),
                source.entered,
            ))
        });
        let Some((card, url, words, entered)) = found else {
            return;
        };
        let quote = words[..words.floor_char_boundary(2048)].to_owned();
        let url = url.to_owned();
        if goes {
            self.front.passage = None;
            if self.notices.passage.is_some() {
                self.quiet(cx);
            }
        }
        let Some(card) = card else {
            if goes {
                self.passage_notice(PassageNotice::Unavailable, cx);
            }
            return;
        };
        let here = Some(card) == self.open_page_id();
        let visiting = goes && self.store.state.canvas.bindings.pages.contains(&card);
        if url.is_empty()
            || (here || visiting)
                && !crate::shell::page::talk::same_page(self.page_address(card).as_deref(), &url)
        {
            if goes {
                let offer = if self.passage_card(card)
                    && let Some(url) = self.passage_url(&url, entered)
                {
                    PassageNotice::Open(Rc::new(Passage {
                        source: card,
                        url,
                        quote,
                    }))
                } else {
                    PassageNotice::Unavailable
                };
                self.passage_notice(offer, cx);
            }
            return;
        }
        if goes {
            self.companion.opening = None;
        }
        if here {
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
            if let Some(url) = self.passage_url(&url, entered) {
                self.open_page(url, m::Origin::Field);
            } else {
                self.passage_notice(PassageNotice::Unavailable, cx);
            }
        }
    }

    fn passage_notice(&mut self, offer: PassageNotice, cx: &mut Context<Self>) {
        self.say_once(ELSEWHERE.into(), Sign::Page, cx);
        self.notices.passage = Some(offer);
    }

    fn passage_url(&self, url: &str, entered: bool) -> Option<String> {
        if entered
            || self.store.link.private
            || self.store.link.temporary
            || !zephium_core::product::valid_url(url)
        {
            return None;
        }
        zephium_core::navigation::external_target(url)
            .filter(|url| !zephium_core::navigation::is_loopback(url))
            .map(String::from)
    }

    fn passage_card(&self, card: CardId) -> bool {
        let bindings = &self.store.state.canvas.bindings;
        !self.store.link.sealed()
            && bindings.pages.contains(&card)
            && !bindings.anonymous.contains(&card)
            && !self.local_pdf(card)
            && self.card(card).is_some()
    }

    pub(in crate::shell) fn open_passage(
        &mut self,
        passage: &Rc<Passage>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(&self.notices.passage, Some(PassageNotice::Open(current)) if Rc::ptr_eq(current, passage))
        {
            return;
        }
        self.quiet(cx);
        let source = passage.source;
        if !self.passage_card(source) {
            return self.passage_notice(PassageNotice::Unavailable, cx);
        }
        let beside = self.beside_cards();
        let visible = self.place.card().into_iter().chain(beside);
        if let Some(id) = std::iter::once(source).chain(visible).find(|&id| {
            self.passage_card(id)
                && self
                    .page_address(id)
                    .is_some_and(|url| same_address(&url, &passage.url))
        }) {
            self.companion.opening = None;
            return self.show_passage(id, passage, w, cx);
        }
        // A second press while the child is being saved shares that open.
        let waiting = self.companion.opening.replace(passage.clone());
        if waiting.is_some_and(|p| p.source == source && p.url == passage.url) {
            return;
        }
        let url = passage.url.clone();
        let front = self.front_card();
        let open = m::Ask::Edit(m::Intent::Open {
            content: m::Open::Page {
                url: url.clone(),
                title: String::new(),
            },
            origin: m::Origin::Card(source),
        });
        self.then_page(open, true, move |s, done, w, cx| {
            let Some(passage) = s
                .companion
                .opening
                .take_if(|p| p.source == source && p.url == url)
            else {
                return;
            };
            if s.front_card() != front || !s.passage_card(source) {
                return;
            }
            let Some(id) = done
                .and_then(|d| d.card)
                .filter(|&id| id != source && s.passage_card(id))
            else {
                return s.passage_notice(PassageNotice::Unavailable, cx);
            };
            s.show_passage(id, &passage, w, cx);
        });
    }

    fn show_passage(
        &mut self,
        id: CardId,
        passage: &Passage,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = passage.source;
        let beside = self.beside_cards();
        let visible = |card| self.place.card() == Some(card) || beside.contains(&card);
        if visible(source) && visible(id) && self.front.beside.is_some() {
            self.enter_side(id, w, cx);
        } else {
            if self.place.card() != Some(source) {
                self.show_page(source, w, cx);
            }
            if id != source {
                self.put_beside(id, w, cx);
            }
        }
        self.follow_page(cx);
        if self.front.card == Some(id) {
            self.front.passage = Some((passage.url.clone(), passage.quote.clone()));
            self.find_passage(cx);
        }
    }

    /// The page load and its presentation arrive on separate feeds. Whichever
    /// comes last sends the quote once, using that document's own epoch.
    pub(in crate::shell) fn find_passage(&mut self, cx: &mut Context<Self>) {
        let Some((url, _)) = &self.front.passage else {
            return;
        };
        let Some(id) = self
            .front
            .card
            .filter(|id| Some(*id) == self.open_page_id())
        else {
            return;
        };
        let Some(page) = self.page_state(id) else {
            return;
        };
        if page.failed || page.gone || (!page.url.is_empty() && !same_address(&page.url, url)) {
            self.front.passage = None;
            return;
        }
        if page.loading
            || page.url.is_empty()
            || !self.front.tools.presented
            || self.front.tools.epoch == 0
        {
            return;
        }
        if let Some((_, quote)) = self.front.passage.take() {
            self.ask_page(
                PageAsk::Passage {
                    quote,
                    scroll: true,
                    epoch: self.front.tools.epoch,
                },
                cx,
            );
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

/// A fragment locates words within a document. A query can select a different document.
fn same_address(address: &str, source: &str) -> bool {
    address.split('#').next() == source.split('#').next()
}
